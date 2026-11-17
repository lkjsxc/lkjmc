"""Check the exhibit edge: reaching it holds the visitor, it never sends them to the arrival."""
import os, shutil, subprocess, tempfile, unittest
from pathlib import Path

HERE=Path(__file__).resolve().parent
HARNESS='''package com.lkjsxc.exhibits;
public final class BoundsProbe {
    public static void main(String[] a) {
        double[] v=new double[a.length-1]; for(int i=1;i<a.length;i++)v[i-1]=Double.parseDouble(a[i]);
        System.out.print(a[0].equals("refuses")?Bounds.refuses(v[0],v[1],v[2],v[3],v[4],v[5]):Bounds.lost(v[0],v[1],v[2],v[3]));
    }
}
'''

def jdk():
    home=os.environ.get('EXHIBITS_JDK')
    if home: return Path(home)/'bin/javac', Path(home)/'bin/java'
    javac,java=shutil.which('javac'),shutil.which('java')
    return (Path(javac),Path(java)) if javac and java else None

@unittest.skipUnless(jdk(),'Set EXHIBITS_JDK or put a JDK on PATH')
class BoundsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp=tempfile.TemporaryDirectory(); root=Path(cls.tmp.name); cls.javac,cls.java=jdk()
        (root/'BoundsProbe.java').write_text(HARNESS)
        subprocess.run([str(cls.javac),'-encoding','UTF-8','-d',str(root/'classes'),str(HERE/'Bounds.java'),str(root/'BoundsProbe.java')],check=True)
        cls.classes=root/'classes'
    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()
    def ask(self,question,*numbers):
        out=subprocess.run([str(self.java),'-cp',str(self.classes),'com.lkjsxc.exhibits.BoundsProbe',question,*map(str,numbers)],check=True,capture_output=True,text=True).stdout
        return {'true':True,'false':False}[out]

    # pass31, proto, last and town arrive at (0.5,115.5) facing north; the edge is at z=-34.5.
    A=(0.5,115.5)
    def test_walking_ahead_past_the_edge_is_held_and_not_carried_to_the_arrival(self):
        self.assertTrue(self.ask('refuses',*self.A,0.5,-34.0,0.5,-35.0))
        self.assertFalse(self.ask('lost',*self.A,0.5,-35.0))
    def test_flying_overshoot_is_held_too(self):
        # 21.6 blocks a second, one client tick late: still an ordinary refused step.
        self.assertTrue(self.ask('refuses',*self.A,0.5,-34.4,0.5,-36.6))
        self.assertFalse(self.ask('lost',*self.A,0.5,-36.6))
    def test_steps_inside_the_radius_are_free(self):
        self.assertFalse(self.ask('refuses',*self.A,0.5,100.0,0.5,99.0))
        self.assertFalse(self.ask('refuses',*self.A,0.5,-33.0,0.5,-34.4))
    def test_a_visitor_outside_can_always_walk_back(self):
        self.assertFalse(self.ask('refuses',*self.A,0.5,-36.0,0.5,-35.5))
        self.assertTrue(self.ask('refuses',*self.A,0.5,-36.0,1.5,-36.0))
    def test_only_a_visitor_far_outside_is_carried_back(self):
        self.assertFalse(self.ask('lost',*self.A,0.5,-42.0))
        self.assertTrue(self.ask('lost',*self.A,0.5,-43.0))
        self.assertTrue(self.ask('lost',*self.A,400.0,115.5))

class WiringTest(unittest.TestCase):
    def test_plugin_uses_the_checked_edge_for_steps_and_for_the_last_resort(self):
        source=(HERE/'FailedAttempts.java').read_text()
        self.assertIn('Bounds.refuses(a.getX(),a.getZ(),f.getX(),f.getZ(),l.getX(),l.getZ())',source)
        self.assertIn('Bounds.lost(a.getX(),a.getZ(),l.getX(),l.getZ()))travel(p,a)',source)
        self.assertNotIn('Math.hypot',source)
    def test_build_compiles_every_source(self):
        self.assertIn("sorted(here.glob('*.java'))",(HERE/'build-plugin.py').read_text())

if __name__=='__main__':unittest.main()
