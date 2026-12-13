package org.rustreader.app;

import android.graphics.Bitmap;
import android.system.Os;
import java.io.*;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.util.Arrays;
import java.util.zip.CRC32;

/** Reuses expensive finished PDF renders after the reader process has exited. */
final class PdfRasterCache {
  // Tablet-sized spreads can exceed the in-memory reuse budget.
  private static final int LIMIT = 24 << 20;
  private static final long TOTAL_LIMIT = 96L << 20;
  private static final int SLOTS = 12;
  private final File folder;
  private final byte[] key;

  PdfRasterCache(
      File root,
      String revision,
      int first,
      int end,
      int width,
      int fitHeight,
      float zoom,
      boolean continuous) {
    folder = new File(root, "pdf-rasters-v1");
    try {
      MessageDigest digest = MessageDigest.getInstance("SHA-256");
      digest.update(revision.getBytes(StandardCharsets.UTF_8));
      key =
          digest.digest(
              ByteBuffer.allocate(24)
                  .putInt(first)
                  .putInt(end)
                  .putInt(width)
                  .putInt(fitHeight)
                  .putInt(Float.floatToIntBits(zoom))
                  .putInt(continuous ? 1 : 0)
                  .array());
    } catch (NoSuchAlgorithmException e) {
      throw new AssertionError(e);
    }
  }

  private File slot() {
    return new File(folder, Integer.toString((key[0] & 255) % SLOTS));
  }

  FixedDocument.PageImage[] load(int count) {
    File file = slot();
    if (count < 1 || count > 3 || !file.isFile() || file.length() > LIMIT + 256) return null;
    try (DataInputStream in =
        new DataInputStream(new BufferedInputStream(new FileInputStream(file)))) {
      byte[] header = new byte[key.length];
      in.readFully(header);
      if (!Arrays.equals(header, key) || in.readInt() != count) return null;
      FixedDocument.PageImage[] images = new FixedDocument.PageImage[count];
      long remaining = LIMIT;
      for (int i = 0; i < count; i++) {
        float pageWidth = in.readFloat(), pageHeight = in.readFloat();
        int w = in.readInt(), h = in.readInt(), len = in.readInt(), checksum = in.readInt();
        if (!(pageWidth > 0 && pageHeight > 0)
            || !Float.isFinite(pageWidth)
            || !Float.isFinite(pageHeight)
            || w < 1
            || h < 1
            || w > 8192
            || h > 8192
            || len != (long) w * h * 4
            || len > remaining) return null;
        byte[] bytes = new byte[len];
        in.readFully(bytes);
        CRC32 crc = new CRC32();
        crc.update(bytes);
        if ((int) crc.getValue() != checksum) return null;
        Bitmap image = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        image.copyPixelsFromBuffer(ByteBuffer.wrap(bytes));
        images[i] = new FixedDocument.PageImage(image, pageWidth, pageHeight);
        remaining -= len;
      }
      return in.read() == -1 ? images : null;
    } catch (IOException | RuntimeException ignored) {
      return null;
    }
  }

  private void install(File temp) throws android.system.ErrnoException {
    // Writers from different reader activities may finish concurrently.
    synchronized (PdfRasterCache.class) {
      File target = slot();
      File[] others = folder.listFiles(f -> !target.equals(f) && f.getName().matches("[0-9]+"));
      if (others == null) return;
      long total = temp.length();
      for (File file : others) total += file.length();
      if (total > TOTAL_LIMIT) {
        Arrays.sort(others, java.util.Comparator.comparingLong(File::lastModified));
        for (File file : others) {
          long length = file.length();
          if (file.delete()) total -= length;
          if (total <= TOTAL_LIMIT) break;
        }
      }
      if (total <= TOTAL_LIMIT) Os.rename(temp.getPath(), target.getPath());
    }
  }

  void store(FixedDocument.PageImage[] pages) {
    long bytes = 0;
    for (FixedDocument.PageImage page : pages) {
      Bitmap b = page.bitmap;
      if (b == null
          || b.getConfig() != Bitmap.Config.ARGB_8888
          || b.getRowBytes() != 4 * b.getWidth()) return;
      bytes += b.getByteCount();
    }
    if (bytes > LIMIT || (!folder.isDirectory() && !folder.mkdirs())) return;
    File temp = null;
    try {
      temp = File.createTempFile("raster-", null, folder);
      try (DataOutputStream out =
          new DataOutputStream(new BufferedOutputStream(new FileOutputStream(temp)))) {
        out.write(key);
        out.writeInt(pages.length);
        for (FixedDocument.PageImage page : pages) {
          Bitmap bitmap = page.bitmap;
          byte[] pixels = new byte[bitmap.getByteCount()];
          bitmap.copyPixelsToBuffer(ByteBuffer.wrap(pixels));
          CRC32 crc = new CRC32();
          crc.update(pixels);
          out.writeFloat(page.width);
          out.writeFloat(page.height);
          out.writeInt(bitmap.getWidth());
          out.writeInt(bitmap.getHeight());
          out.writeInt(pixels.length);
          out.writeInt((int) crc.getValue());
          out.write(pixels);
        }
      }
      install(temp);
    } catch (IOException | android.system.ErrnoException ignored) {
    } finally {
      if (temp != null) temp.delete();
    }
  }
}
