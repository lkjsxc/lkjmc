#!/usr/bin/python3
"""Installed inside each tenant VM. No host/Core credentials enter this guest."""
import hashlib,json,os,pwd,shutil,signal,stat,subprocess,sys,tarfile,threading,uuid,zipfile
from pathlib import Path,PurePosixPath

ROOT=Path('/srv/lkjmc')
CONTROL=Path('/var/lib/lkjmc')
CONFIG=Path('/etc/lkjmc/server.json')
FIFO=Path('/run/lkjmc-game/console')

def atomic(path,value):
 path.parent.mkdir(parents=True,exist_ok=True)
 temporary=path.with_name('.tmp-'+str(uuid.uuid4()))
 with open(temporary,'x') as f:
  json.dump(value,f,ensure_ascii=False);f.flush();os.fsync(f.fileno())
 os.replace(temporary,path)
 fd=os.open(path.parent,os.O_RDONLY)
 try:os.fsync(fd)
 finally:os.close(fd)

def open_zip(source):
 # Bound central-directory allocation before ZipFile constructs ZipInfo objects.
 with open(source,'rb') as stream:
  stream.seek(0,os.SEEK_END);stream.seek(max(0,stream.tell()-65577));tail=stream.read(65577)
 end=tail.rfind(b'PK\x05\x06')
 if end<0 or len(tail)<end+22:raise ValueError('Invalid ZIP directory')
 record=struct.unpack('<4s4H2LH',tail[end:end+22])
 if record[4]==65535 or record[5]>8*1024*1024 or tail[max(0,end-20):end-16]==b'PK\x06\x07':raise ValueError('ZIP64 or oversized ZIP metadata is unsupported; use a bounded tar archive')
 return zipfile.ZipFile(source)

def extract_world(source,destination,limit):
 """Extract a data archive into a new directory, rejecting links, devices and zip bombs."""
 total=0;count=0
 def member(name,size):
  nonlocal total,count
  while name.startswith('./'):name=name[2:]
  name=name.rstrip('/')
  if name=='.':return None
  if not name:return None
  p=PurePosixPath(name)
  if len(name.encode())>240 or len(p.parts)>32:raise ValueError('World archive paths exceed the 240-byte or 32-level limit')
  if p.is_absolute() or '\\' in name or any(x in ('','.','..') for x in name.split('/')):raise ValueError('Unsafe archive path')
  total+=size;count+=1
  if size<0 or total>limit or count>200000:raise ValueError('Expanded world exceeds available storage')
  target=destination.joinpath(*p.parts)
  if not target.resolve().is_relative_to(destination.resolve()):raise ValueError('Archive escapes its directory')
  return target
 def write(target,stream,size):
  target.parent.mkdir(parents=True,exist_ok=True)
  with open(target,'xb') as out:
   remaining=size
   while remaining:
    data=stream.read(min(1048576,remaining))
    if not data:raise ValueError('Truncated archive')
    out.write(data);remaining-=len(data)
   out.flush();os.fsync(out.fileno())
 if zipfile.is_zipfile(source):
  with open_zip(source) as archive:
   for entry in archive.infolist():
    mode=entry.external_attr>>16
    if stat.S_ISLNK(mode) or mode&0o170000 not in (0,stat.S_IFDIR,stat.S_IFREG):raise ValueError('Archive links and special files are forbidden')
    target=member(entry.filename,0 if entry.is_dir() else entry.file_size)
    if target is None:continue
    if entry.is_dir():target.mkdir(parents=True,exist_ok=True)
    else:
     with archive.open(entry) as stream:write(target,stream,entry.file_size)
 else:
  with tarfile.open(source,'r:*') as archive:
   for entry in archive:
    if not entry.isdir() and not entry.isfile():raise ValueError('Archive links and special files are forbidden')
    target=member(entry.name,0 if entry.isdir() else entry.size)
    if target is None:continue
    if entry.isdir():target.mkdir(parents=True,exist_ok=True)
    else:
     with archive.extractfile(entry) as stream:write(target,stream,entry.size)
 if not (destination/'level.dat').is_file():
  roots=list(destination.iterdir())
  if len(roots)!=1 or not roots[0].is_dir() or not (roots[0]/'level.dat').is_file():raise ValueError('World archive must contain level.dat at its root')
  nested=roots[0]
  for child in list(nested.iterdir()):os.rename(child,destination/child.name)
  nested.rmdir()
 return total

def systemctl(*args,check=True):return subprocess.run(['systemctl',*args],check=check,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,timeout=150)
def owner(path):
 account=pwd.getpwnam('lkjmc-game')
 os.chown(path,account.pw_uid,account.pw_gid,follow_symlinks=False)
 if path.is_dir():
  for parent,dirs,files in os.walk(path,followlinks=False):
   for name in dirs+files:os.chown(Path(parent)/name,account.pw_uid,account.pw_gid,follow_symlinks=False)
def receipt_path(job):return CONTROL/'receipts'/(str(uuid.UUID(job))+'.json')
def discard(path):
 if path.is_symlink() or path.is_file():path.unlink()
 elif path.is_dir():shutil.rmtree(path)
def server_stopped():
 result=systemctl('show','lkjmc-game','--property=ActiveState,SubState,MainPID,ControlPID,ControlGroup',check=True)
 values=dict(line.split('=',1) for line in result.stdout.splitlines() if '=' in line)
 if values.get('ActiveState') not in ('inactive','failed') or values.get('SubState') not in ('dead','failed') or values.get('MainPID')!='0' or values.get('ControlPID')!='0':raise ValueError('Stop the game completely before changing files (including activating or stopping processes)')
 group=values.get('ControlGroup')
 if group:
  if not group.startswith('/') or '..' in group.split('/'):raise ValueError('Invalid game process group')
  events=Path('/sys/fs/cgroup'+group)/'cgroup.events'
  if events.exists() and 'populated 0' not in events.read_text().splitlines():raise ValueError('Game processes are still running; wait for a complete stop')

def runtime_configuration(java,memory,software,runtime=None):
 # The service runs as lkjmc-game, while bootstrap runs as root with umask 077.
 # This file contains only public launch settings. Credentials retain their
 # own private modes; changing the directory never changes those files.
 CONFIG.parent.mkdir(parents=True,exist_ok=True)
 if CONFIG.parent.is_symlink() or CONFIG.is_symlink():raise ValueError('Linked runtime configuration is forbidden')
 os.chmod(CONFIG.parent,0o755)
 value={'java':java,'heap_mib':max(256,memory-max(1024,(memory*15+99)//100)),'software':software}
 if runtime is not None:
  value['runtime']=runtime
  launch_command(value) # Reject malformed launch contracts before persisting them.
 if CONFIG.exists():
  if runtime is not None and json.loads(CONFIG.read_text())!=value:raise ValueError('Runtime changed; reconcile the existing server before provisioning')
 else:atomic(CONFIG,value)
 os.chmod(CONFIG,0o644)

def bootstrap(request):
 if Path('/etc/lkjmc-guest-image').read_text().strip()!='rebuild-v1':raise ValueError('Wrong guest image')
 if os.geteuid()!=0:raise ValueError('Guest bootstrap requires the Incus guest agent')
 java=int(request['java']);memory=int(request['memory_mib'])
 if java not in (8,17,21,25) or memory<512:raise ValueError('Invalid runtime limits')
 if not Path(f'/opt/lkjmc/java/{java}/bin/java').is_file():raise ValueError('Selected Java runtime is absent from the pinned image')
 try:pwd.getpwnam('lkjmc-game')
 except KeyError:subprocess.run(['useradd','--system','--home-dir',str(ROOT),'--shell','/usr/sbin/nologin','lkjmc-game'],check=True)
 ROOT.mkdir(parents=True,exist_ok=True);CONTROL.mkdir(parents=True,exist_ok=True)
 for folder in ['incoming','receipts']: (CONTROL/folder).mkdir(exist_ok=True)
 os.chmod(CONTROL,0o700);Path(__file__).parent.chmod(0o755);Path(__file__).chmod(0o755)
 runtime=request.get('runtime')
 # Queued pre-descriptor Paper creates replay the original bootstrap/install
 # contract, including an existing configuration's heap and mutation receipts.
 proxy=not runtime['required_client_mods'] if runtime is not None else request['software']=='paper'
 runtime_configuration(java,memory,request['software'],runtime)
 (ROOT/'eula.txt').write_text('eula=true\n')
 if not (ROOT/'server.properties').exists():
  # A new Purpur 26.3 server came up with its whitelist on (seen 2026-12-27) and shut out its
  # owner. lkjmc's own access rules decide who may enter; owners can still turn it on.
  # Direct clients arrive via Java's transfer handshake. Older runtimes ignore
  # this property; modern ones require it even with online authentication.
  transfers='accepts-transfers=true\n' if runtime is not None and not proxy else ''
  (ROOT/'server.properties').write_text('server-port=25565\nonline-mode='+('false' if proxy and request['software'] in ('paper','purpur','folia') else 'true')+'\nenforce-secure-profile=false\nenable-rcon=false\nwhite-list=false\n'+transfers+'max-players=40\nview-distance=8\nsimulation-distance=6\n')
 if proxy and request['software'] in ('paper','purpur','folia','fabric'):
  (ROOT/'config').mkdir(exist_ok=True)
  secret=request['forwarding_secret']
  if len(secret)<32 or not all(c in '0123456789abcdef' for c in secret):raise ValueError('Invalid forwarding key')
  if request['software']=='fabric':
   (ROOT/'config/FabricProxy-Lite.toml').write_text('hackOnlineMode = true\nhackEarlySend = false\nhackMessageChain = true\nsecret = "'+secret+'"\n')
  else:(ROOT/'config/paper-global.yml').write_text(f'proxies:\n  velocity:\n    enabled: true\n    online-mode: true\n    secret: "{secret}"\n')
 owner(ROOT)
 Path('/etc/systemd/system/lkjmc-game.service').write_text('''[Unit]
Description=lkjmc Minecraft instance
After=network-online.target
Wants=network-online.target
[Service]
Type=simple
User=lkjmc-game
Group=lkjmc-game
WorkingDirectory=/srv/lkjmc
RuntimeDirectory=lkjmc-game
RuntimeDirectoryMode=0700
ExecStart=/usr/local/lib/lkjmc/guest.py run
KillMode=mixed
TimeoutStopSec=120
Restart=no
UMask=0077
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/srv/lkjmc /run/lkjmc-game
LimitNOFILE=65536
[Install]
WantedBy=multi-user.target
''')
 systemctl('daemon-reload');systemctl('disable','lkjmc-game');os.sync()
 return {'configured':True,'server_id':request['server_id']}

# Guest filesystem boundary. All tenant file opens are rooted dirfd operations.
# Linux openat2 resolves the WHOLE path beneath the original root on each open;
# never fall back to Path.resolve followed by a pathname open.
import contextlib,ctypes,datetime,gzip,ipaddress,re,time,fcntl,struct
MAX_TEXT=65536
MAX_ENTRIES=256
MAX_SCAN=4096
MAX_LOG_BYTES=262144
MAX_LOG_EXPANDED=8*1024*1024
MAX_FILE=1024*1024*1024
PASSIVE=('logs','files','file_read')

MANAGED_PATHS=json.loads(Path(__file__).with_name('managed-paths.json').read_text())
def protected(value):
 value=value.lower()
 if any(value==p or value.startswith(p+'/') for p in MANAGED_PATHS):return True
 # Root jars are pinned for managed runtimes, including Fabric's game jar.
 # Custom/legacy servers without a descriptor retain manual jar installation.
 if (value=='server.jar' or value.startswith('server.jar/')) and CONFIG.is_file():
  return json.loads(CONFIG.read_text()).get('runtime') is not None
 return False

def validate_path(value,root=False,internal=False):
 if root and value=='':return value
 if not isinstance(value,str) or not value or len(value.encode())>240 or '\\' in value or any(ord(c)<32 or ord(c)==127 for c in value):raise ValueError('Invalid relative path (maximum 240 bytes)')
 if value.startswith('/') or any(p in ('','.','..') or p.startswith('.') for p in value.split('/')):raise ValueError('Invalid relative path')
 if not internal and protected(value):raise ValueError('Managed configuration, authentication files and credentials are protected')
 return value

class OpenHow(ctypes.Structure):
 _fields_=[('flags',ctypes.c_uint64),('mode',ctypes.c_uint64),('resolve',ctypes.c_uint64)]
libc=ctypes.CDLL(None,use_errno=True)

def rooted_open(root,path,flags=os.O_RDONLY,mode=0):
 how=OpenHow(flags|os.O_NOFOLLOW|os.O_CLOEXEC|(0 if flags & os.O_PATH else os.O_NONBLOCK),mode,0x08|0x04|0x02|0x01) # BENEATH, NO_SYMLINKS, NO_MAGICLINKS, NO_XDEV
 fd=libc.syscall(437,root,os.fsencode(path or '.'),ctypes.byref(how),ctypes.sizeof(how))
 if fd<0:
  e=ctypes.get_errno()
  raise OSError(e,'Unsafe, missing, or inaccessible server path')
 return fd

@contextlib.contextmanager
def root_fd():
 # Anchor ROOT itself without following any ancestor symlink.
 fd=os.open('/',os.O_RDONLY|os.O_DIRECTORY|os.O_CLOEXEC)
 try:
  for part in ROOT.parts[1:]:
   nxt=os.open(part,os.O_RDONLY|os.O_DIRECTORY|os.O_NOFOLLOW|os.O_CLOEXEC,dir_fd=fd);os.close(fd);fd=nxt
  yield fd
 finally:os.close(fd)

@contextlib.contextmanager
def opened(root,path,flags=os.O_RDONLY):
 # O_PATH cannot activate a device or block on a FIFO. Reopen only the checked
 # kernel-held inode, never the tenant pathname after its type check.
 probe=rooted_open(root,path,os.O_PATH | (flags & os.O_DIRECTORY))
 fd=None
 try:
  info=os.fstat(probe)
  if not stat.S_ISDIR(info.st_mode) and (not stat.S_ISREG(info.st_mode) or info.st_nlink!=1):raise ValueError('Links and special files are forbidden')
  fd=os.open('/proc/self/fd/'+str(probe),flags|os.O_CLOEXEC|os.O_NONBLOCK)
  current=os.fstat(fd)
  if (info.st_dev,info.st_ino)!=(current.st_dev,current.st_ino) or (stat.S_ISREG(current.st_mode) and current.st_nlink!=1):raise ValueError('File identity changed during open')
  yield fd
 finally:
  if fd is not None:os.close(fd)
  os.close(probe)

def regular(fd,limit):
 info=os.fstat(fd)
 if not stat.S_ISREG(info.st_mode) or info.st_nlink!=1:raise ValueError('Only single-link regular files are supported; links and special files are forbidden')
 if info.st_size>limit:raise ValueError('File exceeds the bounded read size')
 return info

def read_bytes(root,path,limit):
 with opened(root,path) as fd:
  before=regular(fd,limit);parts=[];total=0
  while True:
   chunk=os.read(fd,min(65536,limit+1-total))
   if not chunk:break
   parts.append(chunk);total+=len(chunk)
   if total>limit:raise ValueError('File grew beyond the read limit')
  after=regular(fd,limit)
  if (before.st_size,before.st_mtime_ns,before.st_ctime_ns)!=(after.st_size,after.st_mtime_ns,after.st_ctime_ns):raise ValueError('File changed while reading; retry')
  return b''.join(parts)

def checked_path(value):
 validate_path(value)
 with root_fd() as root:
  parent,_,name=value.rpartition('/')
  try:
   with opened(root,parent,os.O_RDONLY|os.O_DIRECTORY):pass
   with opened(root,value) as fd:
    info=os.fstat(fd)
    if not stat.S_ISDIR(info.st_mode):regular(fd,MAX_FILE)
  except FileNotFoundError:pass
  except OSError as e:raise ValueError('Links and unsafe paths are forbidden') from e
 return ROOT/value # Compatibility only. Effect operations do not use this pathname.

def files(request):
 path=validate_path(request.get('path',''),root=True);entries=[];truncated=False;scanned=0
 with root_fd() as root,opened(root,path,os.O_RDONLY|os.O_DIRECTORY) as directory:
  with os.scandir(directory) as stream:
   for entry in stream:
    scanned+=1
    if scanned>MAX_SCAN or len(entries)>=MAX_ENTRIES:truncated=True;break
    target='/'.join(filter(None,(path,entry.name)))
    try:
     validate_path(target)
     with opened(root,target) as fd:
      info=os.fstat(fd)
      if stat.S_ISDIR(info.st_mode):kind='directory'
      else:regular(fd,MAX_FILE);kind='file'
     entries.append({'name':entry.name,'path':target,'kind':kind,'bytes':info.st_size if kind=='file' else None,'modified_at':datetime.datetime.fromtimestamp(info.st_mtime,datetime.timezone.utc).isoformat()})
    except (OSError,ValueError):continue
 return {'path':path,'entries':sorted(entries,key=lambda e:(e['kind']!='directory',e['name'])),'truncated':truncated}

def file_read(request):
 path=validate_path(request['path'])
 with root_fd() as root:data=read_bytes(root,path,MAX_TEXT)
 try:text=data.decode('utf-8')
 except UnicodeDecodeError:raise ValueError('This file is not UTF-8 text; use an artifact workflow for binary files')
 if '\0' in text:raise ValueError('Binary files cannot be read as text')
 return {'path':path,'text':text,'bytes':len(data),'sha256':hashlib.sha256(data).hexdigest()}

def snapshot(root,path,tree=False):
 """Bounded content identity; no links, mount traversal, devices or unbounded trees."""
 total=0;count=0;digest=hashlib.sha256()
 def walk(name):
  nonlocal total,count
  count+=1
  if count>200000:raise ValueError('Too many world entries')
  with opened(root,name) as fd:
   info=os.fstat(fd)
   if stat.S_ISDIR(info.st_mode):
    if not tree:raise ValueError('A single regular file is required; directories cannot be deleted')
    names=[]
    with os.scandir(fd) as stream:
     for entry in stream:
      names.append(entry.name)
      if len(names)>200000-count:raise ValueError('Too many world entries')
    digest.update(b'D'+name[len(path):].encode()+b'\0')
    # Pop in ascending digest order so recursion retains only pending names.
    names.sort(reverse=True)
    while names:walk(name+'/'+names.pop())
   else:
    regular(fd,MAX_FILE)
    digest.update(b'F'+name[len(path):].encode()+b'\0')
    h=hashlib.sha256()
    while True:
     chunk=os.read(fd,65536)
     if not chunk:break
     total+=len(chunk)
     if total>MAX_FILE:raise ValueError('Content exceeds the 1 GiB verification bound')
     h.update(chunk)
    regular(fd,MAX_FILE);digest.update(h.digest())
    return info,h.hexdigest()
   return info,None
 try:info,content=walk(path)
 except FileNotFoundError:return None
 # Directory hashes must be independent of the stage/destination name.
 # walk uses relative entry names through the normalized wrapper below.
 return {'dev':info.st_dev,'ino':info.st_ino,'kind':'directory' if stat.S_ISDIR(info.st_mode) else 'file','sha256':content or digest.hexdigest()}


def same_snapshot(root,path,expected,tree=False):
 actual=snapshot(root,path,tree)
 return actual==expected

def rename_new(parent,source,target):
 rc=libc.renameat2(parent,os.fsencode(source),parent,os.fsencode(target),1) # RENAME_NOREPLACE
 if rc:
  e=ctypes.get_errno();raise OSError(e,'Destination already exists or changed; refresh and retry')

def remove_tree(root,path):
 # Only a verified, displaced install tree is eligible; never called by explorer delete.
 with opened(root,path,os.O_RDONLY|os.O_DIRECTORY) as directory:
  with os.scandir(directory) as stream:names=[entry.name for entry in stream]
  for name in names:
   child=path+'/'+name
   with opened(root,child) as fd:info=os.fstat(fd)
   if stat.S_ISDIR(info.st_mode):remove_tree(root,child)
   else:
    if not stat.S_ISREG(info.st_mode) or info.st_nlink!=1:raise ValueError('Displaced world contains unsafe entries')
    os.unlink(name,dir_fd=directory)
  os.fsync(directory)
 parent,_,name=path.rpartition('/')
 with opened(root,parent,os.O_RDONLY|os.O_DIRECTORY) as directory:os.rmdir(name,dir_fd=directory);os.fsync(directory)

def mutation(request,action,internal=False,receipt_extra=None):
 request=dict(request);reconcile_only=request.pop('reconcile_only',False)
 server_stopped()
 path=validate_path(request['path'],internal=internal);job=str(uuid.UUID(request['job_id']))
 receipt=receipt_path(job);digest=hashlib.sha256(json.dumps({'action':action,'request':request,'context':receipt_extra},sort_keys=True).encode()).hexdigest()
 prior=json.loads(receipt.read_text()) if receipt.exists() else None
 if reconcile_only and prior is None:raise ValueError('Authorization expired before preparation; no effect to reconcile')
 if prior and prior['digest']!=digest:raise ValueError('Request changed during recovery; do not reuse a job ID')
 parent,_,name=path.rpartition('/');stage='.lkjmc-stage-'+job;backup='.lkjmc-before-'+job
 staged='/'.join(filter(None,(parent,stage)));displaced='/'.join(filter(None,(parent,backup)))
 tree=action=='install' and request['kind']=='world'
 with root_fd() as root,opened(root,parent,os.O_RDONLY|os.O_DIRECTORY) as directory:
  identity=[os.fstat(directory).st_dev,os.fstat(directory).st_ino]
  if prior and prior['parent']!=identity:raise ValueError('Destination directory changed during recovery')
  if not prior:
   before=snapshot(root,path,tree)
   if tree and before is not None and snapshot(root,path+'/level.dat') is None:raise ValueError('A world archive may replace only an existing world directory or create a new one')
   if action=='directory_create' and before is not None:raise ValueError('Destination already exists')
   if action in ('file_write','file_delete') or action=='install' and not tree:
    if name in ('level.dat','level.dat_old','session.lock') or name.endswith(('.mca','.mcr','.dat')):raise ValueError('Use a complete world archive to replace world data; individual world data files are protected')
   if action in ('file_write','file_delete'):
    expected=request.get('expected_sha256')
    if expected is not None and (not isinstance(expected,str) or not re.fullmatch('[0-9a-f]{64}',expected)):raise ValueError('Invalid expected SHA-256')
    if (before is None and expected is not None) or (before is not None and before['sha256']!=expected):raise ValueError('File changed or already exists; read it again before saving')
    if action=='file_delete' and (before is None or expected is None):raise ValueError('Delete requires the current file SHA-256')
   if action!='file_delete':
    # A pre-prepare leftover is not authoritative. Fail closed, never follow/remove it.
    try:os.stat(stage,dir_fd=directory,follow_symlinks=False)
    except FileNotFoundError:pass
    else:raise ValueError('An unprepared staging file exists; host reconciliation is required')
    if action=='directory_create' or tree:
     os.mkdir(stage,0o700,dir_fd=directory)
     if tree:
      source=CONTROL/'incoming'/str(uuid.UUID(request['artifact_id']))
      with incoming(source) as f:
       regular(f.fileno(),MAX_FILE)
       if hashlib.file_digest(f,'sha256').hexdigest()!=request['sha256']:raise ValueError('Uploaded artifact checksum mismatch')
      extract_world(source,Path('/proc/self/fd')/str(directory)/stage,min(int(request['storage_mib'])*1048576,MAX_FILE,shutil.disk_usage(ROOT).free-134217728))
     owner(Path('/proc/self/fd')/str(directory)/stage)
     os.sync() # Include every newly extracted subdirectory before the prepare receipt.
    else:
     fd=os.open(stage,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600,dir_fd=directory)
     try:
      with os.fdopen(fd,'wb') as out:
       if action=='install':
        source=CONTROL/'incoming'/str(uuid.UUID(request['artifact_id']))
        with incoming(source) as stream:
         regular(stream.fileno(),MAX_FILE);h=hashlib.sha256();total=0
         while True:
          chunk=stream.read(65536)
          if not chunk:break
          total+=len(chunk)
          if total>MAX_FILE:raise ValueError('Artifact exceeds 1 GiB')
          out.write(chunk);h.update(chunk)
         if h.hexdigest()!=request['sha256']:raise ValueError('Uploaded artifact checksum mismatch')
       else:
        data=request['text'].encode('utf-8')
        if len(data)>MAX_TEXT or b'\0' in data:raise ValueError('UTF-8 text is limited to 64 KiB without NUL')
        out.write(data)
       out.flush();os.fsync(out.fileno())
      owner(Path('/proc/self/fd')/str(directory)/stage)
     except BaseException:raise
    after=snapshot(root,staged,tree or action=='directory_create')
   else:after=None
   os.fsync(directory)
   prior={'phase':'prepared','digest':digest,'parent':identity,'before':before,'after':after,**(receipt_extra or {})}
   atomic(receipt,prior)
  expected=prior['after'];before=prior['before']
  actual=snapshot(root,path,tree or action=='directory_create')
  if prior['phase']!='committed':
   if actual!=expected:
    if actual!=before and not (tree and actual is None and snapshot(root,displaced,True)==before):raise ValueError('Destination changed after prepare; reconciliation required')
    server_stopped() # Recheck immediately before the namespace effect.
    if action=='file_delete':os.unlink(name,dir_fd=directory)
    else:
     if snapshot(root,staged,tree or action=='directory_create')!=expected:raise ValueError('Prepared bytes changed; refusing to commit')
     if tree and actual is not None:rename_new(directory,name,backup);os.fsync(directory)
     if before is None or tree or action=='directory_create':rename_new(directory,stage,name)
     else:os.replace(stage,name,src_dir_fd=directory,dst_dir_fd=directory)
    os.fsync(directory)
   if snapshot(root,path,tree or action=='directory_create')!=expected:raise ValueError('Effect verification failed')
   result={'path':path,'effect':'committed'}
   if expected is not None:result['sha256']=request['sha256'] if tree else expected['sha256']
   prior={**prior,'phase':'committed','result':result};atomic(receipt,prior)
  elif actual!=expected:raise ValueError('The committed destination changed; refusing to report an old success')
  if tree and snapshot(root,displaced,True) is not None:
   if not prior.get('cleanup_started'):
    if snapshot(root,displaced,True)!=before:raise ValueError('Displaced world changed; preserve it for reconciliation')
    prior={**prior,'cleanup_started':True};atomic(receipt,prior)
   remove_tree(root,displaced)
  return prior['result']

@contextlib.contextmanager
def incoming(source):
 fd=os.open(source,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
 with os.fdopen(fd,'rb') as stream:
  regular(fd,MAX_FILE)
  yield stream

def install(request):
 # Core marks every uploaded ZIP as a world. One without level.dat, such as a
 # datapack, is an ordinary file when its destination is a ZIP file name.
 if request['kind']=='world' and request['path'].lower().endswith('.zip'):
  with incoming(CONTROL/'incoming'/str(uuid.UUID(request['artifact_id']))) as stream:
   source='/proc/self/fd/'+str(stream.fileno())
   if zipfile.is_zipfile(source):
    with open_zip(source) as archive:
     if not any(name.rsplit('/',1)[-1]=='level.dat' for name in archive.namelist()):request={**request,'kind':'file'}
 return mutation(request,'install')

def verify_managed_auth(properties,paper):
 # Use the same unambiguous parsers as import/settings; canonical JSON is YAML.
 props,unused=import_properties(properties.encode())
 if props.get('online-mode')!='false' or props.get('enable-rcon')!='false':raise ValueError('Managed authentication properties changed; reconcile them before OP')
 value=import_yaml(paper.encode())
 present,velocity=import_nested_get(value,'proxies.velocity')
 if not present or not isinstance(velocity,dict) or velocity.get('enabled') is not True or velocity.get('online-mode') is not True or not isinstance(velocity.get('secret'),str) or not re.fullmatch('[0-9a-f]{32,}',velocity['secret']):raise ValueError('Proxy UUID ownership is not proven by the managed configuration')

def native_operator(request):
 server_stopped()
 if not isinstance(request.get('operator'),bool):raise ValueError('Operator must be a boolean')
 identity=request['identity'];native=str(uuid.UUID(identity['uuid']));name=identity['name']
 if not re.fullmatch('[A-Za-z0-9_]{3,16}',name):raise ValueError('Invalid verified Java name')
 if json.loads(CONFIG.read_text())['software']!='paper':raise ValueError('Only custom Paper native OP is supported')
 with root_fd() as root:
  # Protected properties and the current explicit Velocity mapping must prove UUID forwarding.
  properties=read_bytes(root,'server.properties',MAX_TEXT).decode()
  paper=read_bytes(root,'config/paper-global.yml',MAX_TEXT).decode()
  verify_managed_auth(properties,paper)
  receipt=receipt_path(request['job_id'])
  # Freeze the exact original content in the first receipt. Recovery must use the
  # original precondition/text even after ops.json has already been renamed.
  if receipt.exists():
   prior=json.loads(receipt.read_text());saved=prior.get('operator_request')
   if saved is None or saved['intent']!=request:raise ValueError('OP intent changed during recovery')
   write=saved['write']
  else:
   try:data=read_bytes(root,'ops.json',MAX_TEXT);ops=json.loads(data);expected=hashlib.sha256(data).hexdigest()
   except FileNotFoundError:ops=[];expected=None
   if not isinstance(ops,list) or len(ops)>1000:raise ValueError('Invalid or oversized ops.json')
   for entry in ops:
    if not isinstance(entry,dict) or not isinstance(entry.get('name'),str):raise ValueError('Invalid ops.json entry')
    if entry['name'].lower()==name.lower() and str(uuid.UUID(entry['uuid']))!=native:raise ValueError('Minecraft name belongs to another UUID in ops.json; reconcile identity first')
   ops=[e for e in ops if str(uuid.UUID(e['uuid']))!=native]
   if request['operator']:ops.append({'uuid':native,'name':name,'level':4,'bypassesPlayerLimit':False})
   write={'job_id':request['job_id'],'path':'ops.json','text':json.dumps(ops,ensure_ascii=False,indent=2)+'\n','expected_sha256':expected}
 result=mutation(write,'file_write',internal=True,receipt_extra={'operator_request':{'intent':request,'write':write}})
 with root_fd() as root:
  applied=json.loads(read_bytes(root,'ops.json',MAX_TEXT))
  found=[e for e in applied if str(uuid.UUID(e['uuid']))==native]
  if bool(found)!=request['operator'] or (found and (len(found)!=1 or found[0]['name']!=name or found[0]['level']!=4)):raise ValueError('Native OP effect was not verified')
 return {**result,'member':request['member'],'operator':request['operator'],'native_uuid':native,'effective':'next_start','message':'Minecraft OP is saved and becomes effective at the next game start.'}

def log_date(value):
 if not isinstance(value,str) or not re.fullmatch(r'\d{4}-\d{2}-\d{2}',value):raise ValueError('Choose a UTC date in YYYY-MM-DD format')
 datetime.date.fromisoformat(value);return value

def logs(request):
 date=request.get('date')
 if date is not None:log_date(date)
 dates=set();selected=[];truncated=False;scanned=0
 if any(zone not in ('UTC','GMT') for zone in time.tzname):raise ValueError('Guest log timezone is not proven UTC; historical date selection is unavailable')
 with root_fd() as root:
  try:
   with opened(root,'logs',os.O_RDONLY|os.O_DIRECTORY) as directory,os.scandir(directory) as stream:
    for entry in stream:
     scanned+=1
     if scanned>MAX_SCAN:truncated=True;break
     match=re.fullmatch(r'(\d{4}-\d{2}-\d{2})-(\d+)\.log(?:\.gz)?',entry.name)
     if entry.name!='latest.log' and not match:continue
     try:
      with opened(root,'logs/'+entry.name) as fd:info=regular(fd,MAX_FILE)
      day=log_date(match[1]) if match else datetime.datetime.fromtimestamp(info.st_mtime,datetime.timezone.utc).date().isoformat()
      dates.add(day)
      if date==day or (date is None and entry.name=='latest.log'):selected.append((entry.name,day))
     except (OSError,ValueError):continue
  except FileNotFoundError:raise ValueError('No Minecraft logs exist yet; the game has not produced logs')
  if not selected:return {'lines':[],'date':date,'dates':sorted(dates,reverse=True)[:366],'timezone':'UTC','available':False,'message':'No log is available for this date' if date else 'No latest log is available; choose an archived date','truncated':truncated or len(dates)>366}
  output=b'';expanded=0;compressed=0
  for name,day in sorted(selected,key=lambda pair:(pair[0]=='latest.log',int(re.search(r'-(\d+)\.log',pair[0])[1]) if pair[0]!='latest.log' else 0))[:128]:
   with opened(root,'logs/'+name) as fd:
    regular(fd,MAX_FILE)
    with os.fdopen(os.dup(fd),'rb') as raw:
     # Seek to a bounded tail for latest/uncompressed data; gzip is streamed with
     # a strict aggregate expansion budget. No date ever becomes a shell argument.
     if name.endswith('.gz'):
      size=os.fstat(fd).st_size
      if compressed+size>MAX_LOG_EXPANDED:truncated=True;break
      compressed+=size
      stream=gzip.GzipFile(fileobj=raw)
      with stream:
       while expanded<MAX_LOG_EXPANDED:
        chunk=stream.read(min(65536,MAX_LOG_EXPANDED-expanded))
        if not chunk:break
        expanded+=len(chunk);output=(output+chunk)[-MAX_LOG_BYTES:]
       if expanded>=MAX_LOG_EXPANDED:truncated=True;break
     else:
      size=os.fstat(fd).st_size
      start=max(0,size-min(MAX_LOG_BYTES,MAX_LOG_EXPANDED-expanded));raw.seek(start)
      chunk=raw.read(min(MAX_LOG_BYTES,MAX_LOG_EXPANDED-expanded));expanded+=len(chunk);output=(output+chunk)[-MAX_LOG_BYTES:]
      truncated|=start>0
  lines=output.decode('utf-8',errors='replace').splitlines()
  truncated|=len(lines)>200 or len(output)>=MAX_LOG_BYTES or len(selected)>128 or any(len(line)>1024 for line in lines)
  # 200*1024 characters bounds JSON even with escaped control characters.
  result={'lines':[line[:1024] for line in lines[-200:]],'date':date,'dates':sorted(dates,reverse=True)[:366],'timezone':'UTC','truncated':truncated or len(dates)>366}
  while len(json.dumps(result,ensure_ascii=False).encode())>MAX_LOG_BYTES:
   result['lines'].pop(0);result['truncated']=True
  return result

def console(request):
 job=str(uuid.UUID(request['job_id']));receipt=receipt_path(job);line=request['line'];data=(line+'\n').encode()
 if not line or len(data)>4096 or any(c in line for c in '\r\n\0'):raise ValueError('Invalid console line')
 digest=hashlib.sha256(data).hexdigest()
 if receipt.exists():
  prior=json.loads(receipt.read_text())
  if prior['digest']!=digest:raise ValueError('Console request changed')
  if prior['phase']=='committed':return prior['result']
  if prior['phase']=='abandoned':return {'effect':'none'}
  if prior.get('job_id')!=job or prior.get('authorized_at')!=request['authorized_at']:raise ValueError('Console authorization receipt changed; reconcile without resending')
  return {'effect':'uncertain','prepared_receipt':True,'job_id':job,'command_sha256':digest,'authorized_at':prior['authorized_at'],'prepared_lease_token':prior['lease_token']}
 if request.get('reconcile_only'):
  # Recorded, so that an earlier attempt still on its way cannot send it after this answer.
  atomic(receipt,{'phase':'abandoned','digest':digest});return {'effect':'none'}
 lease=str(uuid.UUID(request['lease_token']));authorized=request['authorized_at']
 if not isinstance(authorized,str) or not authorized:raise ValueError('Console authorization is missing')
 fd=os.open(FIFO,os.O_WRONLY|os.O_NONBLOCK|os.O_NOFOLLOW)
 try:
  if not stat.S_ISFIFO(os.fstat(fd).st_mode):raise ValueError('Console endpoint is not a pipe')
  atomic(receipt,{'phase':'prepared','digest':digest,'job_id':job,'authorized_at':authorized,'lease_token':lease})
  if os.write(fd,data)!=len(data):raise ValueError('Console delivery was partial')
 finally:os.close(fd)
 result={'effect':'committed','delivery':'sent','job_id':job,'command_sha256':digest,'authorized_at':authorized,'prepared_lease_token':lease}
 atomic(receipt,{'phase':'committed','digest':digest,'result':result});return result

CONSOLE_LINES=40
CONSOLE_WAIT_SECONDS=2.0
CONSOLE_QUIET_SECONDS=0.4
LOG_LINE=re.compile(r'\[[^\]]*\] \[([^\]]*)/[A-Z]+\](?: \[[^\]]*\]| \([^)]*\))?:? ?(.*)')
# The answer may be shown to other people. The same moment of the log can hold what somebody
# else wrote or ran, and where they connect from.
LOG_PRIVATE=re.compile(r'\[Not Secure\] |<[^>]+> |\[[^\]]* -> [^\]]*\] |.* issued server command: |.*\blogged in with entity id |.* lost connection: |UUID of player |.* (?:joined|left) the game$|.* has (?:made the advancement|completed the challenge|reached the goal) |\[[^\]]+: .*\]$')

def log_mark():
 with root_fd() as root,opened(root,'logs/latest.log') as fd:
  info=regular(fd,MAX_FILE);return info.st_ino,info.st_size

def hide_addresses(text):
 def hide(match):
  token=match[0].rstrip('.')
  token=token if token.startswith('::') else token.lstrip(':')
  for candidate in (token,token.rpartition(':')[0]):
   try:ipaddress.IPv6Address(candidate)
   except ValueError:continue
   return '[address]'
  return match[0]
 text=re.sub(r'(?<![\d.])\d{1,3}(?:\.\d{1,3}){3}(?![\d.]*\d)','[address]',text)
 return re.sub(r'[0-9A-Fa-f:.]+',hide,text)

def player_names():
 # Vanilla's own record of who has been here. `/say` and `/me` look like a plugin's answer.
 try:
  with root_fd() as root:return {str(entry['name']) for entry in json.loads(read_bytes(root,'usercache.json',1024*1024))}
 except (OSError,ValueError,KeyError,TypeError):return set()

def console_answer(data,names=frozenset()):
 lines=[];shown=False
 for line in data.decode('utf-8',errors='replace').splitlines():
  match=LOG_LINE.match(line)
  if match:
   line=match[2];shown=not re.search(r'Chat|Authenticator',match[1]) and not LOG_PRIVATE.match(line)
   said=re.match(r'\[([^\]]+)\] |\* (\S+) ',line)
   if said and (said[1] or said[2]) in names:shown=False
  # A line without a prefix continues the one before it.
  if shown:lines.append(hide_addresses(re.sub(r'\x1b\[[0-9;]*m|§.|[\x00-\x08\x0b-\x1f\x7f]','',line[:2000]))[:300])
 return {'lines':lines[:CONSOLE_LINES],'truncated':len(lines)>CONSOLE_LINES}

def console_output(mark):
 deadline=time.monotonic()+CONSOLE_WAIT_SECONDS;data=b'';grew=0;names=player_names();answer=console_answer(data)
 while time.monotonic()<deadline and len(data)<MAX_TEXT:
  time.sleep(0.05)
  with root_fd() as root,opened(root,'logs/latest.log') as fd:
   # The game starts a new file at midnight; the answer is then at its beginning.
   start=mark[1]+len(data) if regular(fd,MAX_FILE).st_ino==mark[0] else len(data)
   chunk=os.pread(fd,MAX_TEXT-len(data),start)
  if chunk:data+=chunk;grew=time.monotonic();answer=console_answer(data,names)
  elif answer['lines'] and time.monotonic()-grew>CONSOLE_QUIET_SECONDS:break
 return answer

def console_run(request):
 """Send one line, then read what the game logged about it, without holding the guest's lock."""
 mark=None
 with guest_lock():
  # A repeated request was answered before: what is in the log now is not its answer.
  if request.get('output') and not receipt_path(str(uuid.UUID(request['job_id']))).exists():
   try:mark=log_mark()
   except (OSError,ValueError):pass
  result=console(request)
 if mark:
  # The line is sent. Failing to read the answer must not look like failing to send.
  try:result={**result,'output':console_output(mark)}
  except (OSError,ValueError):pass
 return result

def inspection(request,opening):
 server_stopped()
 marker=CONTROL/'inspection.json';session=str(uuid.UUID(request['id']))
 if marker.exists() and json.loads(marker.read_text())['id']!=session:raise ValueError('Inspection session changed; reconcile before shutdown')
 if opening:
  if systemctl('is-enabled','lkjmc-game',check=False).stdout.strip() not in ('disabled','static'):raise ValueError('Game autostart must be disabled')
  atomic(marker,{'id':session})
 else:
  marker.unlink(missing_ok=True);os.sync()
 return {'guest_ready':True,'game_stopped':True}

def launch_command(config):
 java=int(config['java']);heap=int(config['heap_mib'])
 if java not in (8,17,21,25) or heap<256:raise ValueError('Invalid launch resource settings')
 runtime=config.get('runtime')
 launch=runtime['launch'] if runtime else {'kind':'jar'}
 args=config.get('jvm_args')
 if args is not None:validate_jvm_args(args,heap)
 command=[f'/opt/lkjmc/java/{java}/bin/java','-Duser.timezone=UTC']+(args if args is not None else ['-Xms'+('1024M' if heap>=1024 else '256M'),f'-Xmx{heap}M'])
 if launch['kind']=='argfile':
  kind=runtime['software'];loader=runtime['loader_version'];mc=runtime['version']
  if not all(isinstance(v,str) and re.fullmatch(r'[A-Za-z0-9._+-]{1,64}',v) for v in (loader,mc)):raise ValueError('Invalid pinned loader version')
  if kind=='forge':expected=f'libraries/net/minecraftforge/forge/{mc}-{loader}/unix_args.txt'
  elif kind=='neoforge':expected=f'libraries/net/neoforged/neoforge/{loader}/unix_args.txt'
  else:raise ValueError('Argfiles require a Forge-family runtime')
  if launch['path']!=expected:raise ValueError('Argfile differs from the pinned loader coordinate')
  command.append('@'+expected)
 elif launch['kind']=='fabric':
  if runtime['software']!='fabric':raise ValueError('Fabric launch requires Fabric')
  command+=['-jar','fabric-server-launch.jar']
 elif launch['kind']=='jar':
  if runtime and runtime['software'] not in ('paper','purpur','folia'):raise ValueError('Jar launch requires a Paper-family runtime')
  command+=['-jar','server.jar']
 else:raise ValueError('Unknown launch template')
 return command+['nogui']

def file_sha(path):
 if path.is_symlink() or not path.is_file() or path.stat().st_nlink!=1:raise ValueError('Runtime files must be regular single-link files')
 with path.open('rb') as source:return hashlib.file_digest(source,'sha256').hexdigest()

def fsync_path(path):
 fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW)
 try:os.fsync(fd)
 finally:os.close(fd)

def flush_runtime_files(base,names):
 # Persist file contents/metadata before directory entries, including newly
 # created build/server ancestors. A receipt must never get ahead of these.
 directories={base,ROOT.parent}
 for name in names:
  path=base/name;fsync_path(path)
  directories.update(parent for parent in path.parents if parent.is_relative_to(ROOT.parent))
 for path in sorted(directories,key=lambda p:len(p.parts),reverse=True):fsync_path(path)

def verify_runtime():
 manifest=CONFIG.parent/'runtime-files.json'
 # Custom servers retain the manual jar path; managed runtimes require a build receipt.
 config=json.loads(CONFIG.read_text())
 if config.get('runtime') is None:
  file_sha(ROOT/'server.jar');return
 if not manifest.is_file():raise ValueError('Pinned runtime build has not completed')
 receipt=json.loads(manifest.read_text())
 if receipt['runtime']!=config['runtime']:raise ValueError('Runtime receipt does not match the selected descriptor')
 for name,digest in receipt['files'].items():
  if file_sha(ROOT/name)!=digest:raise ValueError('Runtime file differs from its build receipt: '+name)
 for component in config['runtime'].get('components',[]):
  if file_sha(ROOT/component['path'])!=component['sha256']:raise ValueError('Runtime component is missing or changed')

def build_command(runtime,installer):
 java=f'/opt/lkjmc/java/{runtime["java"]}/bin/java'
 if runtime['software']=='fabric':
  return [java,'-XX:ActiveProcessorCount=4','-jar',str(installer),'server','-mcversion',runtime['version'],'-loader',runtime['loader_version'],'-downloadMinecraft']
 if runtime['software'] in ('forge','neoforge'):return [java,'-XX:ActiveProcessorCount=4','-jar',str(installer),'--installServer']
 raise ValueError('Runtime does not use an installer')

def runtime_build(request):
 """Isolated provisioning build inside the tenant VM; never executed by the host.

 Only a private scratch tree is writable to the unprivileged installer. It sees
 neither live world data nor forwarding/control credentials. The generated
 library/argfile manifest is durable before any runtime file is installed.
 """
 server_stopped();job=str(uuid.UUID(request['job_id']));receipt=receipt_path(job)
 runtime=request['runtime'];config=json.loads(CONFIG.read_text())
 if config.get('runtime')!=runtime or runtime['sha256']!=request['sha256']:raise ValueError('Build descriptor changed')
 launch_command(config)
 source=CONTROL/'incoming'/str(uuid.UUID(request['artifact_id']))
 if file_sha(source)!=runtime['sha256']:raise ValueError('Installer checksum mismatch')
 if receipt.exists():
  saved=json.loads(receipt.read_text())
  if saved['runtime']!=runtime:raise ValueError('Build receipt changed')
  if saved['phase']=='committed':
   for name,digest in saved['files'].items():
    if file_sha(ROOT/name)!=digest:raise ValueError('Installed runtime changed; reconcile before rebuilding')
   return {'effect':'committed','files':len(saved['files']),'installer_sha256':runtime['sha256']}
 else:
  base=ROOT.parent/'lkjmc-build'
  if base.is_symlink():raise ValueError('Linked build directory')
  base.mkdir(mode=0o755,exist_ok=True)
  os.chmod(base,0o755) # mkdir's mode is masked by the root helper's private umask.
  stage=base/job
  if stage.exists():discard(stage)
  stage.mkdir(mode=0o700);owner(stage)
  if runtime['launch']['kind']=='jar':shutil.copyfile(source,stage/'server.jar')
  else:
   installer=stage/'installer.jar';shutil.copyfile(source,installer);owner(installer)
   # systemd creates the build sandbox INSIDE this already isolated VM. No host
   # paths, sockets, credentials, world files or imported mods are mounted here.
   command=['systemd-run','--quiet','--wait','--pipe','--collect',
    '--unit=lkjmc-build-'+job,'--uid=lkjmc-game',
    '--property=NoNewPrivileges=yes','--property=PrivateTmp=yes',
    '--property=ProtectSystem=strict','--property=ProtectHome=yes',
    '--property=ReadWritePaths='+str(stage),
    '--property=InaccessiblePaths='+str(ROOT)+' '+str(CONTROL)+' '+str(CONFIG.parent),
    '--property=WorkingDirectory='+str(stage),'--property=RuntimeMaxSec=600',
    '--property=MemoryMax='+str(max(2048,config['heap_mib']))+'M',
    '--property=CPUQuota=400%',*build_command(runtime,installer)]
   # Installer diagnostics stay in the guest. Never return arbitrary installer output.
   with (stage/'build.log').open('wb') as log:
    subprocess.run(command,check=True,stdout=log,stderr=subprocess.STDOUT,timeout=660)
   installer.unlink();(stage/'build.log').unlink()
  expected=runtime['launch'].get('path') if runtime['launch']['kind']=='argfile' else ('fabric-server-launch.jar' if runtime['launch']['kind']=='fabric' else 'server.jar')
  file_sha(stage/expected)
  files={}
  for path in sorted(stage.rglob('*')):
   if path.is_symlink():raise ValueError('Installer generated a link')
   if path.is_dir():continue
   name=path.relative_to(stage).as_posix()
   if name.split('/')[0] not in ('libraries','server.jar','fabric-server-launch.jar','fabric-server-launcher.properties','run.sh','run.bat','user_jvm_args.txt'):
    # Installer logs are diagnostic only and cannot become executable runtime inputs.
    if name.endswith('.log'):continue
    raise ValueError('Unexpected installer output: '+name)
   files[name]=file_sha(path)
  flush_runtime_files(stage,files)
  saved={'phase':'prepared','runtime':runtime,'files':files,'stage':str(stage)}
  atomic(receipt,saved)
 # Replays finish the same manifest; they never run an installer over live data.
 stage=Path(saved['stage'])
 for name,digest in saved['files'].items():
  target=ROOT/name
  if target.exists():
   if file_sha(target)!=digest:raise ValueError('Existing runtime conflicts with pinned build: '+name)
  else:
   if file_sha(stage/name)!=digest:raise ValueError('Staged runtime changed')
   target.parent.mkdir(parents=True,exist_ok=True)
   for parent in target.parents:
    if parent==ROOT:break
    os.chmod(parent,0o755)
   if not target.parent.resolve().is_relative_to(ROOT.resolve()):raise ValueError('Runtime target escapes server root')
   os.replace(stage/name,target)
  os.chown(target,0,0);os.chmod(target,0o644)
 if runtime['launch']['kind']=='fabric':
  # Minecraft unpacks its own libraries beside the pinned ones on the first start, as the game
  # user. The sticky bit still keeps that user from replacing or removing root's pinned files.
  group=ROOT.stat().st_gid
  for path in sorted({p for name in saved['files'] for p in (ROOT/name).parents if p.is_relative_to(ROOT/'libraries')}):
   os.chown(path,0,group);os.chmod(path,0o1775)
 flush_runtime_files(ROOT,saved['files'])
 atomic(CONFIG.parent/'runtime-files.json',{'runtime':runtime,'files':saved['files']});os.chmod(CONFIG.parent/'runtime-files.json',0o644)
 fsync_path(CONFIG.parent/'runtime-files.json')
 saved['phase']='committed';atomic(receipt,saved)
 discard(stage);os.sync()
 return {'effect':'committed','files':len(saved['files']),'installer_sha256':runtime['sha256']}

def runtime_component(request):
 server_stopped();config=json.loads(CONFIG.read_text())
 component={'path':request['path'],'sha256':request['sha256']}
 if not any(all(c[k]==v for k,v in component.items()) for c in config['runtime']['components']):raise ValueError('Component is not pinned in the runtime descriptor')
 source=CONTROL/'incoming'/str(uuid.UUID(request['artifact_id']))
 if file_sha(source)!=request['sha256']:raise ValueError('Component checksum mismatch')
 target=ROOT/request['path'];target.parent.mkdir(parents=True,exist_ok=True);os.chmod(target.parent,0o755)
 if target.is_symlink() or not target.parent.resolve().is_relative_to(ROOT.resolve()):raise ValueError('Linked component path')
 if target.exists() and file_sha(target)!=request['sha256']:raise ValueError('Existing component differs')
 if not target.exists():
  temporary=target.with_name('.lkjmc-component-'+target.name)
  try:
   # The guest lock serializes provisioning. An interrupted pre-publication
   # copy is disposable; it must never become an authoritative destination.
   temporary.unlink(missing_ok=True)
   with temporary.open('xb') as output,source.open('rb') as stream:
    shutil.copyfileobj(stream,output);output.flush()
   if file_sha(temporary)!=request['sha256']:raise ValueError('Staged component checksum mismatch')
   os.chown(temporary,0,0);os.chmod(temporary,0o644);fsync_path(temporary)
   os.replace(temporary,target)
  finally:temporary.unlink(missing_ok=True)
 os.chown(target,0,0);os.chmod(target,0o644)
 flush_runtime_files(ROOT,[request['path']])
 return {'effect':'committed','sha256':request['sha256']}

def game_status():
 # Upgrading this script leaves an existing runner alive. Only new runners write
 # startup.json, so null explicitly preserves legacy ping-based readiness until restart.
 status=systemctl('show','lkjmc-game','--property=ActiveState,Result').stdout
 values=dict(line.split('=',1) for line in status.splitlines() if '=' in line)
 marker=FIFO.parent/'startup.json'
 elapsed=max(0,int(time.monotonic()-json.loads(marker.read_text())['monotonic'])) if marker.is_file() else None
 return {'elapsed_seconds':elapsed,'ready':(FIFO.parent/'ready').is_file() if marker.is_file() else None,'active':values.get('ActiveState') in ('active','activating'),'failed':values.get('ActiveState')=='failed' or values.get('Result') not in (None,'success')}

def run():
 # Privileged dispatch('start') checks barriers in root-private CONTROL.
 # This launcher runs as lkjmc-game and cannot traverse that directory.
 config=json.loads(CONFIG.read_text());command=launch_command(config)
 verify_runtime()
 ready=FIFO.parent/'ready';ready.unlink(missing_ok=True)
 atomic(FIFO.parent/'startup.json',{'monotonic':time.monotonic()})
 if FIFO.exists():FIFO.unlink()
 os.mkfifo(FIFO,0o600);fd=os.open(FIFO,os.O_RDWR)
 child=subprocess.Popen(command,cwd=ROOT,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,bufsize=1)
 def output():
  for line in child.stdout:
   sys.stdout.write(line);sys.stdout.flush()
   if re.search(r'Done \(.*\)! For help, type',line):ready.touch(mode=0o600)
 output_thread=threading.Thread(target=output,daemon=True);output_thread.start()
 lock=threading.Lock()
 def send(line):
  with lock:
   if child.poll() is None:child.stdin.write(line+'\n');child.stdin.flush()
 def reader():
  with os.fdopen(fd) as stream:
   for line in stream:
    try:send(line.rstrip('\n'))
    except (BrokenPipeError,OSError):break
 threading.Thread(target=reader,daemon=True).start()
 signal.signal(signal.SIGTERM,lambda *_:send('stop'))
 signal.signal(signal.SIGINT,lambda *_:send('stop'))
 code=child.wait();output_thread.join();FIFO.unlink(missing_ok=True);return code

GUEST_LOCK_WAIT_SECONDS=2.0

@contextlib.contextmanager
def guest_lock():
 CONTROL.mkdir(parents=True,exist_ok=True)
 fd=os.open(CONTROL/'operations.lock',os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW|os.O_NONBLOCK,0o600)
 try:
  regular(fd,1024)
  # Status observations and bounded import chunks share this inode. Brief
  # contention must not abort an entire resumable import and power-cycle its VM.
  deadline=time.monotonic()+GUEST_LOCK_WAIT_SECONDS
  while True:
   try:
    fcntl.flock(fd,fcntl.LOCK_EX|fcntl.LOCK_NB);break
   except BlockingIOError:
    remaining=deadline-time.monotonic()
    if remaining<=0:raise ValueError('Another guest operation is still running; wait and retry')
    time.sleep(min(0.02,remaining))
  yield
 finally:os.close(fd)

# Administrator imports use bounded chunks, independent of the browser upload limit.
IMPORT_CHUNK=8*1024*1024
IMPORT_MANIFEST_MAX=32*1024*1024
IMPORT_REPORT_MAX=1024*1024
IMPORT_FILES_MAX=200000
IMPORT_IDENTITY_FILES=('ops.json','whitelist.json','banned-players.json','banned-ips.json')
IMPORT_PROPERTIES={
 'difficulty':('enum',('peaceful','easy','normal','hard')),
 'gamemode':('enum',('survival','creative','adventure','spectator')),
 'view-distance':('int',(2,32)), 'simulation-distance':('int',(2,32)),
 'max-players':('int',(1,1000)), 'spawn-protection':('int',(0,100000)),
 'max-world-size':('int',(1,29999984)),
 'pvp':('bool',()), 'allow-flight':('bool',()), 'allow-nether':('bool',()),
 'hardcore':('bool',()), 'force-gamemode':('bool',()),
 'generate-structures':('bool',()), 'spawn-monsters':('bool',()),
 'white-list':('bool',()), 'enforce-whitelist':('bool',()),
 'level-name':('path',()), 'level-seed':('text',()), 'level-type':('text',()),
 'motd':('text',())}

IMPORT_CONFIG_FILES=('commands.yml','help.yml','permissions.yml','purpur.yml','config/paper-global.yml','config/paper-world-defaults.yml','paper.yml','bukkit.yml','spigot.yml')
IMPORT_MANAGED_PROPERTIES={'server-ip':'','server-port':'25565','query.port':'25565','enable-query':'false','enable-rcon':'false','rcon.port':'25575','rcon.password':'','management-server-enabled':'false','management-server-secret':'','management-server-port':'0','management-server-host':'localhost','management-server-tls-enabled':'true','online-mode':'true','prevent-proxy-connections':'false','enforce-secure-profile':'false','accepts-transfers':'true'}

def import_config_file(path):
 return path in IMPORT_CONFIG_FILES or (path.endswith('/paper-world.yml') and not protected(path))

def import_excluded(path):
 # Authentication files are data for this administrator path, unlike owner uploads.
 if path in IMPORT_IDENTITY_FILES or path in IMPORT_CONFIG_FILES or path in ('server.properties','user_jvm_args.txt'):return False
 return protected(path) or path.split('/')[0] in ('server.jar','libraries','versions','cache') or any(p.startswith('.') for p in path.split('/'))

def import_hash(path):
 with open(path,'rb') as stream:return hashlib.file_digest(stream,'sha256').hexdigest()

def import_manifest(value,storage_mib,runtime_ref):
 if value.get('schema')!=2 or value.get('runtime_ref')!=runtime_ref or not isinstance(runtime_ref,str) or not runtime_ref or len(runtime_ref)>240:raise ValueError('Import runtime/manifest mismatch')
 validate_jvm_args(value.get('jvm_args'),2**31-1)
 files=value.get('files');directories=value.get('directories');excluded=value.get('excluded')
 if not isinstance(files,list) or not files or not isinstance(directories,list) or not isinstance(excluded,list) or len(files)+len(directories)+len(excluded)>IMPORT_FILES_MAX:raise ValueError('Invalid import inventory')
 paths=set();total=0
 def checksum(s):
  if not isinstance(s,str) or len(s)!=64 or any(c not in '0123456789abcdef' for c in s):raise ValueError('Invalid import checksum')
 for path in directories:
  validate_path(path,internal=True)
  if path in paths or import_excluded(path):raise ValueError('Duplicate or managed import path')
  paths.add(path)
 for file in files:
  path=validate_path(file['path'],internal=True)
  if path in paths or import_excluded(path):raise ValueError('Duplicate or managed import path')
  paths.add(path);checksum(file['sha256'])
  size=file['bytes'];chunks=file['chunks']
  if type(size)!=int or size<0 or not isinstance(chunks,list):raise ValueError('Invalid import size')
  for i,chunk in enumerate(chunks):
   checksum(chunk['sha256'])
   if type(chunk['bytes'])!=int or not 0<chunk['bytes']<=IMPORT_CHUNK or (i<len(chunks)-1 and chunk['bytes']!=IMPORT_CHUNK):raise ValueError('Invalid import chunk size')
  if sum(c['bytes'] for c in chunks)!=size:raise ValueError('Import chunk manifest size mismatch')
  total+=size
 if total!=value.get('bytes') or total>int(storage_mib)*1024*1024:raise ValueError('Import exceeds storage allowance or manifest size mismatch')
 file_paths={f['path'] for f in files}
 for path in paths:
  if any('/'.join(path.split('/')[:i]) in file_paths for i in range(1,len(path.split('/')))):raise ValueError('File/directory collision in import manifest')
 if not any(p=='level.dat' or p.endswith('/level.dat') for p in file_paths):raise ValueError('No level.dat in server import')
 return value

def import_dataversion(path):
 # Parse the full bounded NBT tree; reading a magic prefix alone is not verification.
 import io
 with gzip.open(path,'rb') as stream:data=stream.read(32*1024*1024+1)
 if len(data)>32*1024*1024:raise ValueError('level.dat NBT exceeds verification bound')
 stream=io.BytesIO(data);version=None;nodes=0
 def read(n):
  if n<0 or n>len(data):raise ValueError('Invalid NBT size')
  b=stream.read(n)
  if len(b)!=n:raise ValueError('Truncated level.dat NBT')
  return b
 def number(fmt):return struct.unpack(fmt,read(struct.calcsize(fmt)))[0]
 def string():return read(number('>H')).replace(b'\xc0\x80',b'\x00').decode('utf-8',errors='surrogatepass')
 def tag(kind,depth=0,name='',in_data=False):
  nonlocal version,nodes
  nodes+=1
  if depth>64 or nodes>1000000:raise ValueError('level.dat NBT complexity exceeds bound')
  if kind in (1,2,3,4,5,6):
   value=number({1:'>b',2:'>h',3:'>i',4:'>q',5:'>f',6:'>d'}[kind])
   if depth==2 and in_data and name=='DataVersion' and kind==3:
    if version is not None:raise ValueError('Duplicate level.dat DataVersion')
    version=value
  elif kind in (7,11,12):
   length=number('>i')
   if length<0:raise ValueError('Invalid NBT array length')
   read(length*{7:1,11:4,12:8}[kind])
  elif kind==8:string()
  elif kind==9:
   child=number('>B');length=number('>i')
   if length<0 or length>1000000:raise ValueError('Invalid NBT list length')
   for _ in range(length):tag(child,depth+1)
  elif kind==10:
   while True:
    child=number('>B')
    if child==0:break
    label=string();tag(child,depth+1,label,in_data or depth==0 and label=='Data' and child==10)
  else:raise ValueError('Invalid NBT tag')
 if number('>B')!=10:raise ValueError('level.dat root must be a compound')
 string();tag(10)
 if stream.read(1) or version is None or version<0:raise ValueError('Unreadable level.dat DataVersion')
 return version

def validate_jvm_args(args,heap):
 if not isinstance(args,list) or len(args)>256 or sum(len(a) for a in args if isinstance(a,str))>16384:raise ValueError('Invalid JVM arguments')
 for arg in args:
  if not isinstance(arg,str) or not arg.startswith('-') or arg in ('-jar','-cp','-classpath','--class-path','--module-path','-p','-m','--module') or arg.startswith(('--module=','--class-path=','--module-path=')) or any(ord(c)<32 for c in arg):raise ValueError('JVM arguments must be individual flags; launch templates are managed')
 # Require explicit heap bounds. Never silently resize a source server.
 sizes={}
 for arg in args:
  match=re.fullmatch(r'-Xm([sx])(\d+)([kKmMgG]?)',arg)
  if match:
   key,n,unit=match.groups()
   if key in sizes:raise ValueError('Duplicate JVM memory setting')
   sizes[key]=int(n)*{'':1,'k':1024,'m':1024**2,'g':1024**3}[unit.lower()]
  elif arg.startswith(('-Xms','-Xmx','-XX:MaxRAM','-XX:InitialRAM','-XX:MinRAM','-XX:MaxHeapSize','-XX:InitialHeapSize','-XX:Flags=','-XX:VMOptionsFile=')):raise ValueError('Use explicit -Xms and -Xmx memory settings')
 if set(sizes)!={'s','x'} or not 0<sizes['s']<=sizes['x']<=heap*1024**2:raise ValueError('Imported heap exceeds target allowance; allocate a larger target')

def import_yaml(raw):
 import yaml
 class UniqueLoader(yaml.SafeLoader):
  def compose_node(self,parent,index):
   if self.check_event(yaml.AliasEvent):raise ValueError('YAML aliases are unsupported')
   return super().compose_node(parent,index)
  def construct_mapping(self,node,deep=False):
   pairs=self.construct_pairs(node,deep)
   result={}
   for key,value in pairs:
    if not isinstance(key,str) or key in result:raise ValueError('YAML configuration keys must be unique strings')
    result[key]=value
   return result
 try:value=yaml.load(raw,Loader=UniqueLoader)
 except (yaml.YAMLError,RecursionError):raise ValueError('Invalid YAML configuration') from None
 if value is None:value={}
 if not isinstance(value,dict):raise ValueError('Configuration must be a YAML mapping')
 # Restrict to JSON data; reject dates, binary, non-finite numbers and deep trees.
 def check(value,depth=0):
  if depth>32:raise ValueError('Configuration nesting exceeds limit')
  if isinstance(value,dict):
   for key,item in value.items():
    if not isinstance(key,str):raise ValueError('Invalid configuration key')
    check(item,depth+1)
  elif isinstance(value,list):
   for item in value:check(item,depth+1)
  elif type(value)==int and not -(2**63)<=value<2**64:raise ValueError('Configuration integer exceeds JSON range')
  elif value is not None and type(value) not in (str,int,float,bool):raise ValueError('Unsupported configuration value')
 check(value);json.dumps(value,allow_nan=False)
 return value

def import_nested_get(value,key):
 for part in key.split('.'):
  if not isinstance(value,dict) or part not in value:return False,None
  value=value[part]
 return True,value

def import_nested_set(value,key,new):
 parts=key.split('.')
 for part in parts[:-1]:
  if part not in value:value[part]={}
  if not isinstance(value[part],dict):raise ValueError('Managed configuration parent must be a mapping')
  value=value[part]
 value[parts[-1]]=new

def import_settings_request(root,job,name,text):
 try:
  existing=snapshot(root,name);expected=existing['sha256'] if existing else None
 except FileNotFoundError:expected=None
 return {'job_id':str(uuid.uuid5(uuid.UUID(job),name)),'path':name,'text':text,'expected_sha256':expected}

def settings_apply(request):
 settings=request['settings'];revision=request['revision']
 if type(revision)!=int or revision<1:raise ValueError('Invalid settings revision')
 marker=CONTROL/'settings-applied.json'
 digest=hashlib.sha256(json.dumps(settings,sort_keys=True).encode()).hexdigest()
 if marker.exists():
  previous=json.loads(marker.read_text())
  if previous['revision']>revision:raise ValueError('Stale settings revision')
  if previous['revision']==revision:
   if previous['sha256']!=digest:raise ValueError('Settings revision changed')
   return {'applied_revision':revision}
 server_stopped()
 intent=CONTROL/'settings'/f'{revision}.json'
 if intent.exists():
  prepared=json.loads(intent.read_text())
  if prepared['sha256']!=digest:raise ValueError('Settings revision changed')
  return settings_commit(prepared,marker)
 config=json.loads(CONFIG.read_text())
 args=settings.get('jvm_args')
 if args is not None:config['jvm_args']=args;launch_command(config)
 changes=[]
 with root_fd() as root:
  properties,unused=import_properties(read_bytes(root,'server.properties',MAX_TEXT))
  editable=settings.get('properties',{})
  if any(k in IMPORT_MANAGED_PROPERTIES for k in editable):raise ValueError('Managed property cannot be edited')
  validated,unused=import_properties(('\n'.join(import_property_encode(k)+'='+import_property_encode(v) for k,v in editable.items())+'\n').encode())
  # Full replacement of editable properties; preserve the managed destination values.
  properties={**{k:v for k,v in properties.items() if k in IMPORT_MANAGED_PROPERTIES},**validated}
  text='\n'.join(import_property_encode(k)+'='+import_property_encode(v) for k,v in sorted(properties.items()))+'\n'
  changes.append(('server.properties',text))
  for name,value in settings.get('configs',{}).items():
   if not import_config_file(name):raise ValueError('Unsupported configuration path')
   value=import_yaml(json.dumps(value).encode())
   locked=managed_yaml_keys(name)
   try:current=import_yaml(read_bytes(root,name,MAX_TEXT))
   except FileNotFoundError:current={}
   for key in locked:
    if import_nested_get(value,key)[0]:raise ValueError('Managed forwarding setting cannot be edited')
    present,old=import_nested_get(current,key)
    if present:import_nested_set(value,key,old)
   changes.append((name,json.dumps(value,ensure_ascii=False,separators=(',',':'))+'\n'))
  if any(len(text.encode())>MAX_TEXT for name,text in changes):raise ValueError('Settings file exceeds limit')
  requests=[]
  for name,text in changes:
   mkdirs(root,name.rpartition('/')[0])
   job=str(uuid.uuid5(uuid.NAMESPACE_URL,'lkjmc-settings:'+str(revision)+':'+digest+':'+name))
   requests.append(import_settings_request(root,job,name,text))
 prepared={'revision':revision,'sha256':digest,'config':config,'requests':requests}
 atomic(intent,prepared)
 return settings_commit(prepared,marker)

def settings_commit(prepared,marker):
 for request in prepared['requests']:mutation(request,'file_write',internal=True)
 atomic(CONFIG,prepared['config']);os.chmod(CONFIG,0o644)
 atomic(marker,{'revision':prepared['revision'],'sha256':prepared['sha256']})
 return {'applied_revision':prepared['revision']}

def managed_yaml_keys(name):
 return {
  'config/paper-global.yml':('proxies.velocity.enabled','proxies.velocity.online-mode','proxies.velocity.secret','proxies.bungee-cord.online-mode','proxies.proxy-protocol'),
  'paper.yml':('settings.velocity-support.enabled','settings.velocity-support.online-mode','settings.velocity-support.secret'),
  'spigot.yml':('settings.bungeecord',),'bukkit.yml':('settings.query-plugins',)
 }.get(name,())

def import_properties(data):
 # java.util.Properties escaping/continuations, with duplicate keys rejected.
 # Decode into typed values, then re-escape on output so a MOTD cannot add keys.
 values={};ignored=[];logical=[];pending=''
 for physical in re.split(r'\r\n|\r|\n',data.decode('utf-8')):
  line=pending+physical.lstrip(' \t\f')
  trailing=len(line)-len(line.rstrip('\\'))
  if trailing%2:pending=line[:-1];continue
  logical.append(line);pending=''
 if pending:raise ValueError('Truncated Java properties continuation')
 def unescape(text):
  result=[];i=0
  while i<len(text):
   c=text[i];i+=1
   if c=='\\':
    if i==len(text):raise ValueError('Truncated Java properties escape')
    c=text[i];i+=1
    if c=='u':
     digits=text[i:i+4]
     if len(digits)!=4 or not re.fullmatch('[0-9A-Fa-f]{4}',digits):raise ValueError('Invalid Java properties Unicode escape')
     c=chr(int(digits,16));i+=4
    else:c={'n':'\n','r':'\r','t':'\t','f':'\f'}.get(c,c)
   result.append(c)
  # Java stores supplementary characters as UTF-16 surrogate pairs.
  return ''.join(result).encode('utf-16','surrogatepass').decode('utf-16')
 for line in logical:
  if not line or line.startswith(('#','!')):continue
  escaped=False;end=len(line)
  for i,c in enumerate(line):
   if not escaped and c in '=:\t\f ':end=i;break
   if c=='\\' and not escaped:escaped=True
   else:escaped=False
  key=unescape(line[:end]);value=line[end:].lstrip(' \t\f')
  if value.startswith(('=',':')):value=value[1:].lstrip(' \t\f')
  if key in values or key in ignored:raise ValueError('Duplicate imported property')
  value=unescape(value);kind,bounds=IMPORT_PROPERTIES.get(key,('text',()))
  if not key or len(key)>1024 or any(ord(c)<32 for c in key):raise ValueError('Invalid property key')
  if kind=='bool' and value not in ('true','false'):raise ValueError('Invalid boolean gameplay property')
  if kind=='enum' and value not in bounds:raise ValueError('Invalid gameplay property choice')
  if kind=='int' and (not value.isdecimal() or not bounds[0]<=int(value)<=bounds[1]):raise ValueError('Gameplay property outside allowed range')
  if kind=='path':validate_path(value,internal=True)
  if len(value)>1024 or any(ord(c)<32 and c not in '\n\r\t' for c in value):raise ValueError('Invalid gameplay property')
  values[key]=value
 return values,ignored

def import_property_encode(value):
 return ''.join({'\\':'\\\\','\n':'\\n','\r':'\\r','\t':'\\t','=':'\\=',':':'\\:',' ':'\\ ','#':'\\#','!':'\\!'}.get(c,c) for c in value)

def mkdirs(root,path):
 parent=''
 for part in path.split('/') if path else []:
  with opened(root,parent,os.O_RDONLY|os.O_DIRECTORY) as fd:
   try:
    os.mkdir(part,0o755,dir_fd=fd)
    account=pwd.getpwnam('lkjmc-game')
    os.chown(part,account.pw_uid,account.pw_gid,dir_fd=fd,follow_symlinks=False)
    os.fsync(fd)
   except FileExistsError:pass
  parent='/'.join(filter(None,(parent,part)))
  with opened(root,parent,os.O_RDONLY|os.O_DIRECTORY):pass

def import_job(request):
 job=str(uuid.UUID(request['job_id']));base=CONTROL/'imports'/job
 base.mkdir(mode=0o700,parents=True,exist_ok=True)
 return job,base

def import_begin(request):
 server_stopped();job,base=import_job(request)
 source=CONTROL/'incoming'/f'{job}.manifest'
 if source.stat().st_size>IMPORT_MANIFEST_MAX:raise ValueError('Import manifest exceeds metadata bound')
 data=source.read_bytes()
 if hashlib.sha256(data).hexdigest()!=request['manifest_sha256']:raise ValueError('Import manifest checksum mismatch')
 value=import_manifest(json.loads(data),request['storage_mib'],request['runtime_ref'])
 del data
 receipt=base/'receipt.json'
 if receipt.exists():
  saved=json.loads(receipt.read_bytes())
  if saved['manifest_sha256']!=request['manifest_sha256'] or saved['runtime_ref']!=request['runtime_ref']:raise ValueError('Cannot resume with a changed manifest')
 else:
  # Keep all staging and the old destination until verification succeeds.
  if shutil.disk_usage(ROOT).free<value['bytes']+64*1024*1024:raise ValueError('Guest has insufficient space to stage the import')
  atomic(base/'manifest.json',value)
  atomic(receipt,{'phase':'receiving','manifest_sha256':request['manifest_sha256'],'runtime_ref':request['runtime_ref']})
 (base/'tree').mkdir(mode=0o700,exist_ok=True)
 atomic(CONTROL/'import-block.json',{'job_id':job})
 phase=json.loads(receipt.read_bytes())['phase'];remaining=0
 if phase=='receiving':
  # Re-measure verified bytes instead of reserving the whole tree again on
  # resume. File lengths alone cannot prove completion (sparse/corrupt chunks).
  for file in value['files']:
   target=base/'tree'/file['path']
   if not target.exists():remaining+=file['bytes'];continue
   with open(target,'rb') as stream:
    for index,chunk in enumerate(file['chunks']):
     stream.seek(index*IMPORT_CHUNK);data=stream.read(chunk['bytes'])
     if len(data)!=chunk['bytes'] or hashlib.sha256(data).hexdigest()!=chunk['sha256']:remaining+=chunk['bytes']
     del data
 return {'ready':True,'phase':phase,'remaining_bytes':remaining}

def import_chunk(request):
 server_stopped();job,base=import_job(request)
 manifest=json.loads((base/'manifest.json').read_bytes());saved=json.loads((base/'receipt.json').read_bytes())
 if saved['phase']!='receiving':return {'present':True}
 file=manifest['files'][request['file']];index=request.get('chunk',0)
 target=base/'tree'/file['path'];target.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
 if not file['chunks']:
  with open(target,'ab'):pass
  return {'present':True}
 chunk=file['chunks'][index];offset=index*IMPORT_CHUNK
 if target.exists():
  with open(target,'rb') as stream:stream.seek(offset);data=stream.read(chunk['bytes'])
  if len(data)==chunk['bytes'] and hashlib.sha256(data).hexdigest()==chunk['sha256']:return {'present':True}
  del data
 if request.get('probe'):return {'present':False}
 incoming=CONTROL/'incoming'/f'{job}.chunk'
 if incoming.stat().st_size!=chunk['bytes']:raise ValueError('Corrupted import chunk size')
 data=incoming.read_bytes()
 if hashlib.sha256(data).hexdigest()!=chunk['sha256']:raise ValueError('Corrupted import chunk checksum')
 fd=os.open(target,os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW,0o600)
 try:
  written=0
  while written<len(data):written+=os.pwrite(fd,data[written:],offset+written)
  os.fsync(fd)
 finally:os.close(fd)
 incoming.unlink();return {'present':True}

def import_verify_tree(tree,manifest,properties=False):
 worlds=[]
 descriptor=os.open(tree,os.O_RDONLY|os.O_DIRECTORY|os.O_NOFOLLOW)
 try:
  for file in manifest['files']:
   if properties and (file['path']=='server.properties' or import_config_file(file['path'])):continue
   with opened(descriptor,file['path']) as fd:
    info=regular(fd,2**63-1)
    with os.fdopen(os.dup(fd),'rb') as stream:checksum=hashlib.file_digest(stream,'sha256').hexdigest()
    if info.st_size!=file['bytes'] or checksum!=file['sha256']:raise ValueError('Import file hash/size mismatch')
    if Path(file['path']).name=='level.dat':worlds.append({'path':file['path'],'data_version':import_dataversion('/proc/self/fd/'+str(fd)),'sha256':file['sha256']})
 finally:os.close(descriptor)
 return worlds

def import_result(manifest,saved):
 return {'effect':'committed','verified':True,'observed':'stopped','game_stopped':True,
  'manifest_sha256':saved['manifest_sha256'],'runtime_ref':saved['runtime_ref'],
  'file_count':len(manifest['files']),'bytes':manifest['bytes'],'worlds':saved['worlds'],
  'identities':saved['identities'],'excluded':manifest['excluded'],
  'overrides':saved['overrides'],'settings':saved['settings'],
  'ignored_properties':[],'properties':{k:v for k,v in saved['properties'].items() if k in IMPORT_PROPERTIES}}

def import_finish(request):
 server_stopped();job,base=import_job(request)
 manifest=json.loads((base/'manifest.json').read_bytes());saved=json.loads((base/'receipt.json').read_bytes());tree=base/'tree'
 receiving=saved['phase']=='receiving'
 if receiving:
  for path in manifest['directories']:(tree/path).mkdir(mode=0o700,parents=True,exist_ok=True)
  worlds=import_verify_tree(tree,manifest)
  identities=[]
  for name in IMPORT_IDENTITY_FILES:
   path=tree/name
   if not path.exists():continue
   if path.stat().st_size>2*1024*1024:raise ValueError('Import identity file exceeds metadata bound')
   entries=json.loads(path.read_bytes())
   if not isinstance(entries,list) or len(entries)>10000:raise ValueError('Invalid imported identity list')
   for entry in entries:
    if not isinstance(entry,dict):raise ValueError('Invalid imported identity entry')
    if name=='banned-ips.json':
     if not isinstance(entry.get('ip'),str):raise ValueError('Invalid IP ban entry')
     continue
    native=str(uuid.UUID(entry['uuid']));name_value=entry.get('name','')
    if not isinstance(name_value,str) or len(name_value)>64:raise ValueError('Invalid imported identity name')
    if name=='ops.json' and (type(entry.get('level'))!=int or not 1<=entry['level']<=4):raise ValueError('Invalid OP level')
    identities.append({'source':name,'uuid':native,'name':name_value})
    if len(identities)>3000:raise ValueError('Import identity report exceeds metadata bound')
  properties={};ignored=[]
  if (tree/'server.properties').exists():
   if (tree/'server.properties').stat().st_size>MAX_TEXT:raise ValueError('Imported properties exceed metadata bound')
   properties,ignored=import_properties((tree/'server.properties').read_bytes())
  with root_fd() as root:current_properties=import_properties(read_bytes(root,'server.properties',MAX_TEXT))[0]
  if properties.get('level-name',current_properties.get('level-name','world')) not in {str(Path(w['path']).parent) for w in worlds}:raise ValueError('Imported level-name has no verified level.dat')
  overrides=[];effective=dict(properties)
  controlled=dict(IMPORT_MANAGED_PROPERTIES)
  controlled['online-mode']=current_properties.get('online-mode','true')
  controlled['accepts-transfers']=current_properties.get('accepts-transfers','false')
  for key,value in controlled.items():
   if key in properties and properties[key]!=value:
    secret=any(word in key for word in ('password','secret'))
    overrides.append({'path':'server.properties','key':key,'old':'<redacted>' if secret else properties[key],'new':'<redacted>' if secret else value})
   effective[key]=value
  # Existing destination gameplay defaults survive when absent in the source.
  effective={**current_properties,**effective}
  requests=[]
  with root_fd() as root:
   if (tree/'server.properties').exists():
    text='\n'.join(f'{import_property_encode(k)}={import_property_encode(v)}' for k,v in sorted(effective.items()))+'\n'
    requests.append(import_settings_request(root,job,'server.properties',text))
   configs={}
   for name in [file['path'] for file in manifest['files'] if import_config_file(file['path'])]:
    if not (tree/name).exists():continue
    raw=(tree/name).read_bytes()
    if len(raw)>MAX_TEXT:raise ValueError('Imported configuration exceeds metadata bound')
    value=import_yaml(raw)
    # Forwarding and authentication always come from the managed destination.
    managed={}
    if name=='config/paper-global.yml':
     managed={'proxies.velocity.enabled':False,'proxies.velocity.online-mode':True,'proxies.velocity.secret':'','proxies.bungee-cord.online-mode':True,'proxies.proxy-protocol':False}
     try:destination=import_yaml(read_bytes(root,name,MAX_TEXT))
     except FileNotFoundError:destination={}
     for key in ('proxies.velocity.enabled','proxies.velocity.online-mode','proxies.velocity.secret'):
      present,old=import_nested_get(destination,key)
      if present:managed[key]=old
    elif name=='spigot.yml':managed={'settings.bungeecord':False}
    elif name=='paper.yml':managed={'settings.velocity-support.enabled':False,'settings.velocity-support.online-mode':True,'settings.velocity-support.secret':''}
    elif name=='bukkit.yml':managed={'settings.query-plugins':False}
    for key,new in managed.items():
     present,old=import_nested_get(value,key)
     if present and old!=new:
      secret=key.endswith('secret')
      overrides.append({'path':name,'key':key,'old':'<redacted>' if secret else old,'new':'<redacted>' if secret else new})
     import_nested_set(value,key,new)
    # Forwarding secret stays in the guest, never in Core/job receipts.
    public=json.loads(json.dumps(value))
    for key in managed:
     parent=public
     parts=key.split('.')
     for part in parts[:-1]:parent=parent.get(part,{})
     parent.pop(parts[-1],None)
    configs[name]=public
    requests.append(import_settings_request(root,job,name,json.dumps(value,ensure_ascii=False,separators=(',',':'))+'\n'))
  args=manifest['jvm_args']
  launch=json.loads(CONFIG.read_text());launch['jvm_args']=args;launch_command(launch)
  settings={'properties':{k:v for k,v in effective.items() if k not in controlled},'configs':configs,'jvm_args':args}
  if any(len(change['text'].encode())>MAX_TEXT for change in requests):raise ValueError('Effective configuration exceeds file limit')
  saved.update(phase='committing',settings_requests=requests,launch=launch,worlds=worlds,identities=identities,properties=properties,overrides=overrides,settings=settings)
 # Bound the exact public envelope (including exclusions and stdout's newline)
 # before persisting commit intent or touching the destination, also on recovery.
 result=import_result(manifest,saved)
 if len((json.dumps(result,ensure_ascii=False)+'\n').encode())>IMPORT_REPORT_MAX:raise ValueError('Import verification report exceeds metadata bound')
 if receiving:
  os.sync() # Persist verified stage contents and directory entries before commit intent.
  atomic(base/'receipt.json',saved)
 # Each rename has a deterministic backup; after power loss the same job can
 # distinguish a completed move from a missing stage. Never delete old data.
 for path in manifest['directories']:
  with root_fd() as root:
   mkdirs(root,path)
 for file in manifest['files']:
  name=file['path']
  if name=='server.properties' or import_config_file(name):continue
  stage=tree/name;old=base/'previous'/name
  with root_fd() as root:
   parent,_,leaf=name.rpartition('/');mkdirs(root,parent)
   with opened(root,parent,os.O_RDONLY|os.O_DIRECTORY) as directory:
    if stage.exists():
     try:
      with opened(root,name) as fd:regular(fd,2**63-1)
      if old.exists():raise ValueError('Import destination changed during commit')
      old.parent.mkdir(parents=True,exist_ok=True);os.rename(leaf,old,src_dir_fd=directory)
      previous_fd=os.open(old.parent,os.O_RDONLY|os.O_DIRECTORY)
      try:os.fsync(previous_fd);os.fsync(directory)
      finally:os.close(previous_fd)
     except FileNotFoundError:pass
     owner(stage);os.chmod(stage,0o600);os.rename(stage,leaf,dst_dir_fd=directory);os.fsync(directory)
     stage_fd=os.open(stage.parent,os.O_RDONLY|os.O_DIRECTORY)
     try:os.fsync(stage_fd)
     finally:os.close(stage_fd)
 for change in saved['settings_requests']:
  with root_fd() as root:mkdirs(root,str(PurePosixPath(change['path']).parent) if '/' in change['path'] else '')
  mutation(change,'file_write',internal=True)
  source=tree/change['path']
  if source.exists():
   retained=base/'source'/change['path'];retained.parent.mkdir(parents=True,exist_ok=True)
   os.rename(source,retained)
 if saved['launch'] is not None:
  atomic(CONFIG,saved['launch']);os.chmod(CONFIG,0o644)
 import_verify_tree(ROOT,manifest,properties=True)
 saved.update(phase='verified',result=result);atomic(base/'receipt.json',saved)
 # Core still holds maintenance until it has settled identities. The agent never starts it.
 return result


def main():
 action=sys.argv[1]
 if action=='run':sys.exit(run())
 if os.geteuid()!=0 or Path('/etc/lkjmc-guest-image').read_text().strip()!='rebuild-v1':raise ValueError('Not an lkjmc guest control context')
 request=json.load(sys.stdin)
 if 'job_id' in request:os.environ['LKJMC_GUEST_JOB']=str(uuid.UUID(request['job_id']))
 if action=='console':result=console_run(request)
 else:
  with guest_lock():result=dispatch(action,request)
 print(json.dumps(result,ensure_ascii=False))
def dispatch(action,request):
 if action=='bootstrap':result=bootstrap(request)
 elif action=='install':result=install(request)
 elif action=='runtime_build':result=runtime_build(request)
 elif action=='runtime_component':result=runtime_component(request)
 elif action=='files':result=files(request)
 elif action=='file_read':result=file_read(request)
 elif action in ('file_write','file_delete','directory_create'):result=mutation(request,action)
 elif action=='operator':result=native_operator(request)
 elif action=='import_begin':result=import_begin(request)
 elif action=='import_chunk':result=import_chunk(request)
 elif action=='import_finish':result=import_finish(request)
 elif action=='settings_apply':result=settings_apply(request)
 elif action in ('import_release','import_restore_release'):
  marker=CONTROL/'import-block.json'
  if marker.exists():
   server_stopped()
   # Only the authorized snapshot restore path may reconcile an older barrier.
   # Ordinary starts must still name the import that owns the barrier.
   restored=json.loads(marker.read_bytes())['job_id']
   job,base=import_job({'job_id':restored} if action=='import_restore_release' else request)
   if json.loads(marker.read_bytes())['job_id']!=job:raise ValueError('Another import owns the start barrier')
   if json.loads((base/'receipt.json').read_bytes())['phase']!='verified':raise ValueError('Import verification is incomplete')
   marker.unlink();os.sync()
  result={'released':True}
 elif action=='start':
  if (CONTROL/'import-block.json').exists():raise ValueError('Import verification must finish before starting Minecraft')
  if (CONTROL/'inspection.json').exists():raise ValueError('Close file inspection before starting Minecraft')
  systemctl('start','lkjmc-game');result={'starting':True}
 elif action=='inspection_release':
  marker=CONTROL/'inspection.json'
  if marker.exists():
   server_stopped();marker.unlink();os.sync()
  result={'released':True}
 elif action in ('inspection_open','inspection_close'):
  result=inspection(request,action=='inspection_open')
 elif action=='stop':
  systemctl('stop','lkjmc-game');os.sync()
  status=systemctl('show','lkjmc-game','--property=Result','--value').stdout.strip()
  if status not in ('success','exit-code'):raise ValueError('Game did not stop cleanly; inspect the logs')
  result={'stopped':True,'service_result':status}
 elif action=='inspection_ready':
  server_stopped()
  enabled=systemctl('is-enabled','lkjmc-game',check=False).stdout.strip()
  if enabled not in ('disabled','static'):raise ValueError('Game autostart must be disabled by a reviewed guest upgrade')
  result={'guest_ready':True,'game_stopped':True}
 elif action=='status':
  result=game_status()
 elif action=='logs':result=logs(request)
 else:raise ValueError('Unknown guest operation')
 return result

def failed_effect(action):
 # Only a rejected mutation before its durable prepare record can be declared effect-free.
 # Keep bootstrap and stop interruptions for reconciliation. A console line is written only
 # after its record: without one, a job for a game that has just ended would retry forever
 # and hold back every later operation, even a stop.
 if action in PASSIVE:return 'none'
 if action in ('install','file_write','file_delete','directory_create','operator','console'):
  try:
   # The job UUID is recovered from an explicit environment set in main, never a path from the archive.
   job=os.environ.get('LKJMC_GUEST_JOB')
   if job and not receipt_path(job).exists():return 'none'
  except Exception:pass
 return 'uncertain'

if __name__=='__main__':
 try:main()
 except Exception as error:
  message=error.strerror if isinstance(error,OSError) and error.strerror else str(error)
  print(json.dumps({'error':message,'effect':failed_effect(sys.argv[1])},ensure_ascii=False))
  if sys.argv[1]=='run':sys.exit(1)
