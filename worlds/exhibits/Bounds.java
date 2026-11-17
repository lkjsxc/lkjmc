package com.lkjsxc.exhibits;

/** Horizontal limit of an exhibit, as plain arithmetic that is checked without a server. */
final class Bounds {
    /** Walking radius around the arrival; assemble.py keeps 12 render chunks beyond it. */
    static final double RADIUS=150;
    /** Slack before a visitor whose steps were never seen is carried back to the arrival. */
    static final double SLACK=8;

    static double distance(double ax,double az,double x,double z) { return Math.hypot(x-ax,z-az); }

    /** A step is refused when it ends outside the radius without bringing the visitor closer. */
    static boolean refuses(double ax,double az,double fromX,double fromZ,double toX,double toZ) {
        double to=distance(ax,az,toX,toZ);
        return to>RADIUS && !(to<distance(ax,az,fromX,fromZ));
    }

    /** Last resort only: refused steps keep a visitor inside, so this is not the ordinary edge. */
    static boolean lost(double ax,double az,double x,double z) { return distance(ax,az,x,z)>RADIUS+SLACK; }
}
