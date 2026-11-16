"""Check lossless chunk cropping, not a second implementation of the geometry."""
import hashlib, struct, tempfile, unittest
from pathlib import Path
from assemble import crop

class CropTest(unittest.TestCase):
    def test_payload_and_timestamps_survive_without_source_mutation(self):
        with tempfile.TemporaryDirectory() as tmp:
            src=Path(tmp)/'src';src.mkdir();dst=Path(tmp)/'dst'
            # Distinct incompressible-looking opaque chunk payloads: crop never needs NBT.
            header=bytearray(8192);payload=bytearray()
            for i in (0,1,31,1023):
                data=struct.pack('>I',17)+b'\x02'+bytes([i%256])*16
                header[i*4:i*4+4]=(2+len(payload)//4096).to_bytes(3,'big')+b'\x01'
                header[4096+i*4:4100+i*4]=struct.pack('>I',123456+i)
                payload.extend(data+b'\0'*(4096-len(data)))
            p=src/'r.0.0.mca';p.write_bytes(header+payload);before=p.read_bytes()
            receipt=crop(src,dst,{'x':0.5,'z':0.5})
            self.assertEqual(receipt['chunks'],2)
            self.assertEqual(p.read_bytes(),before)
            out=(dst/p.name).read_bytes()
            for i in (0,1):
                old=int.from_bytes(before[i*4:i*4+3],'big')*4096
                new=int.from_bytes(out[i*4:i*4+3],'big')*4096
                self.assertEqual(before[old:old+4096],out[new:new+4096])
                self.assertEqual(before[4096+i*4:4100+i*4],out[4096+i*4:4100+i*4])
            self.assertEqual(out[31*4:31*4+4],b'\0'*4)
            self.assertEqual(out[1023*4:1023*4+4],b'\0'*4)

if __name__=='__main__':unittest.main()
