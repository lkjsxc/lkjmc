#!/usr/bin/env python3
"""Add up to six south-wall exhibits while preserving every existing world and arrival."""
import argparse, hashlib, json, shutil
from pathlib import Path
from assemble import COPY, prepare_exhibit

ADDITIONAL=[
 ('proto','最初の試作','地形づくりの一回目。ここから五十九回、直しました。'),
 ('last','最後の版','九十九回目まで直した地形。ここで作り方を変えました。'),
 ('forest','湖畔の植え替え','人が作った木を八本、湖のそばに植え替えました。継ぎ目が残っています。'),
 ('town','重なった町','配布されている中世の建物を三十棟、自動で置いたもの。重なり、浮いています。'),
 ('isles','浮かぶ島','数式のノイズだけで作った島です。人の手は入っていません。'),
 ('maze','生け垣の迷路','プログラムが掘った迷路です。まんなかまで行けます。')]

def hashes(world):
    return {str(p.relative_to(world)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(world.rglob('*')) if p.is_file()}

def main():
    p=argparse.ArgumentParser();p.add_argument('--base',type=Path,required=True);p.add_argument('--sources',type=Path,required=True);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
    assert not a.output.exists();specs=json.loads(a.sources.read_text());old=json.loads((a.base/'plugins/FailedAttempts/config.yml').read_text())
    assert set(old['exhibits'])=={k for k,_,_ in COPY}|{'oak'}
    shutil.copytree(a.base,a.output);config=json.loads(json.dumps(old));receipts={};preserved={}
    for key in old['exhibits']:
        before=hashes(a.base/('exhibit_'+key));after=hashes(a.output/('exhibit_'+key));assert before==after;preserved[key]={'files':len(before),'sha256':hashlib.sha256(json.dumps(before,sort_keys=True).encode()).hexdigest()}
    order=[]
    for key,title,line in ADDITIONAL:
        if key not in specs:continue
        config['exhibits'][key],receipts[key]=prepare_exhibit(key,title,line,specs[key],a.output)
        config['exhibits'][key]['minimum_y']=specs[key].get('minimum_y',-63);order.append(key)
    assert len(order)<=6
    if 'isles' in specs and specs['isles'].get('native_trees'):
        config['generation']={'enabled':True,'native_oaks':specs['isles']['native_trees']}
    config['hall']={'half':21,'arrival':[-20.5,65.,4.5,-90.,0.],'south':order}
    for key in old['exhibits']:assert config['exhibits'][key]==old['exhibits'][key]
    (a.output/'plugins/FailedAttempts/config.yml').write_text(json.dumps(config,ensure_ascii=False,indent=2)+'\n')
    receipt={'north':[k for k,_,_ in COPY],'south':order,'preserved_worlds':preserved,'new_worlds':receipts,'hall':config['hall'],'bytes':sum(p.stat().st_size for p in a.output.rglob('*') if p.is_file())}
    (a.output.parent/(a.output.name+'-receipt.json')).write_text(json.dumps(receipt,ensure_ascii=False,indent=2)+'\n');print(json.dumps({'exhibits':6+len(order),'bytes':receipt['bytes'],'north_unchanged':True}))

if __name__=='__main__':main()
