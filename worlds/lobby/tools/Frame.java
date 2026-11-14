import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;
import javax.imageio.stream.ImageOutputStream;

/**
 * Converts an Xvfb framebuffer dump (XWD, 32 bpp TrueColor) to a scaled JPEG.
 *
 * <p>Usage: {@code java Frame.java <Xvfb_screen0> <out.jpg> <width> <quality 0-1>}
 */
public final class Frame {
  public static void main(String[] args) throws IOException {
    BufferedImage source = readXwd(new File(args[0]));
    int width = Integer.parseInt(args[2]);
    int height = Math.round(source.getHeight() * (width / (float) source.getWidth()));
    BufferedImage scaled = new BufferedImage(width, height, BufferedImage.TYPE_INT_RGB);
    var g = scaled.createGraphics();
    g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
    g.setRenderingHint(RenderingHints.KEY_RENDERING, RenderingHints.VALUE_RENDER_QUALITY);
    g.drawImage(source, 0, 0, width, height, null);
    g.dispose();
    ImageWriter writer = ImageIO.getImageWritersByFormatName("jpeg").next();
    ImageWriteParam param = writer.getDefaultWriteParam();
    param.setCompressionMode(ImageWriteParam.MODE_EXPLICIT);
    param.setCompressionQuality(Float.parseFloat(args[3]));
    try (ImageOutputStream out = ImageIO.createImageOutputStream(new File(args[1]))) {
      writer.setOutput(out);
      writer.write(null, new IIOImage(scaled, null, null), param);
    }
    writer.dispose();
  }

  private static BufferedImage readXwd(File file) throws IOException {
    try (DataInputStream in = new DataInputStream(new FileInputStream(file))) {
      int[] h = new int[25];
      for (int i = 0; i < h.length; i++) h[i] = in.readInt();
      int headerSize = h[0], width = h[4], height = h[5], byteOrder = h[7];
      int bitsPerPixel = h[11], bytesPerLine = h[12], colormapEntries = h[19];
      if (bitsPerPixel != 32) throw new IOException("Unsupported XWD depth " + bitsPerPixel);
      in.skipNBytes(headerSize - 100L + colormapEntries * 12L);
      byte[] line = new byte[bytesPerLine];
      BufferedImage image = new BufferedImage(width, height, BufferedImage.TYPE_INT_RGB);
      for (int y = 0; y < height; y++) {
        in.readFully(line);
        for (int x = 0; x < width; x++) {
          int o = x * 4;
          int r, g, b;
          if (byteOrder == 0) {
            b = line[o] & 255; g = line[o + 1] & 255; r = line[o + 2] & 255;
          } else {
            r = line[o + 1] & 255; g = line[o + 2] & 255; b = line[o + 3] & 255;
          }
          image.setRGB(x, y, (r << 16) | (g << 8) | b);
        }
      }
      return image;
    }
  }
}
