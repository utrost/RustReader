package org.rustreader.app;

import android.app.Application;
import android.content.ComponentCallbacks2;
import android.content.Context;
import android.graphics.Color;
import android.graphics.pdf.PdfDocument;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.*;

final class PdfResumeCheck {
  static String verify(Context context) throws Exception {
    File file = File.createTempFile("rustreader-resume-", ".pdf", context.getCacheDir());
    try {
      write(file, Color.GREEN);
      FixedDocument.PageImage[] first = read(context, file, 640, 900, 1, false);
      FixedDocument.PageImage[] second = read(context, file, 640, 800, 1, false);
      check(second[0].bitmap.getPixel(10, 10) == Color.GREEN, "Incorrect initial PDF page");
      boolean reusable;
      try (ParcelFileDescriptor fd =
          ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)) {
        reusable = PdfResume.revision(context, fd, "fixture") != null;
      }
      if (!reusable) {
        check(first[0].bitmap != second[0].bitmap, "Coarse timestamps reused a bitmap");
        return "The renderer restored the spread on a filesystem or API with coarse timestamps";
      }
      check(
          first[0].bitmap == second[0].bitmap && first[1].bitmap == second[1].bitmap,
          "The same screen-sized PDF spread was rendered twice");
      FixedDocument.PageImage[] fit = read(context, file, 640, 250, 1, true);
      check(
          fit[0].bitmap != second[0].bitmap && fit[0].bitmap.getHeight() <= 250,
          "Fit-to-page reused the wrong viewport");
      FixedDocument.PageImage[] zoom = read(context, file, 640, 900, 2, false);
      check(zoom[0].bitmap.getWidth() > first[0].bitmap.getWidth(), "Zoom reused a smaller bitmap");

      first = read(context, file, 640, 900, 1, false);
      write(file, Color.BLUE);
      second = read(context, file, 640, 900, 1, false);
      check(
          second[0].bitmap != first[0].bitmap && second[0].bitmap.getPixel(10, 10) == Color.BLUE,
          "Rewriting a same-size, same-mtime PDF displayed stale pixels");
      ((Application) context.getApplicationContext())
          .onTrimMemory(ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL);
      first = read(context, file, 640, 900, 1, false);
      check(first[0].bitmap != second[0].bitmap, "Memory pressure kept the previous spread");
      // A large zoomed spread can exceed the retention budget even when its
      // individual bitmaps still fit the renderer's display budget.
      try (FixedDocument large = new FixedDocument(context, Uri.fromFile(file));
          ParcelFileDescriptor fd =
              ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)) {
        FixedDocument.PageImage[] images = large.render(1, 3, 2400, 1900, 2, false);
        long bytes =
            (long) images[0].bitmap.getAllocationByteCount()
                + images[1].bitmap.getAllocationByteCount();
        check(bytes > (8L << 20), "Test spread did not exceed the cache budget");
        String revision = PdfResume.revision(context, fd, large.identity);
        check(PdfResume.restore(revision, 1, 3, 2400, 0, 2) == null, "Oversized spread retained");
      }
      verifyTabletDiskCache(context, file);
      return "PDF spread reuse, source replacement, zoom, fit, memory trim and size cap";
    } finally {
      file.delete();
    }
  }

  private static void verifyTabletDiskCache(Context context, File file) throws Exception {
    File root =
        java.nio.file.Files.createTempDirectory(context.getCacheDir().toPath(), "raster-test")
            .toFile();
    File folder = new File(root, "pdf-rasters-v1");
    try {
      FixedDocument.PageImage[] pages = read(context, file, 2944, 1425, 1, true);
      long bytes = (long) pages[0].bitmap.getByteCount() + pages[1].bitmap.getByteCount();
      check(bytes > (8L << 20) && bytes < (24L << 20), "Expected a tablet-sized spread");
      check(folder.mkdir(), "Could not create fixture cache");
      // Seed all slots with sparse files to exercise total-budget eviction.
      for (int i = 0; i < 12; i++)
        try (RandomAccessFile seed =
            new RandomAccessFile(new File(folder, Integer.toString(i)), "rw")) {
          seed.setLength(8L << 20);
        }
      PdfRasterCache cache = new PdfRasterCache(root, "test-revision", 1, 3, 2944, 1425, 1, false);
      cache.store(pages);
      FixedDocument.PageImage[] restored = cache.load(2);
      check(
          restored != null
              && restored[0].bitmap.sameAs(pages[0].bitmap)
              && restored[1].bitmap.sameAs(pages[1].bitmap),
          "Tablet spread lost pixels on disk");
      long total = 0;
      for (File entry : folder.listFiles()) total += entry.length();
      check(total <= (96L << 20), "Disk cache exceeded its total budget");
    } finally {
      File[] entries = folder.listFiles();
      if (entries != null) for (File entry : entries) entry.delete();
      folder.delete();
      root.delete();
    }
  }

  private static FixedDocument.PageImage[] read(
      Context context, File file, int width, int height, float zoom, boolean fit) throws Exception {
    try (FixedDocument document = new FixedDocument(context, Uri.fromFile(file))) {
      return document.render(1, 3, width, height, zoom, fit);
    }
  }

  private static void write(File file, int color) throws IOException {
    PdfDocument document = new PdfDocument();
    try (FileOutputStream stream = new FileOutputStream(file)) {
      for (int i = 0; i < 4; i++) {
        PdfDocument.PageInfo info =
            new PdfDocument.PageInfo.Builder(300 + i * 20, 430 + i * 10, i + 1).create();
        PdfDocument.Page page = document.startPage(info);
        page.getCanvas().drawColor(i == 1 ? color : Color.YELLOW);
        document.finishPage(page);
      }
      document.writeTo(stream);
    } finally {
      document.close();
    }
    try (RandomAccessFile padded = new RandomAccessFile(file, "rw")) {
      padded.setLength(12000);
    }
    if (!file.setLastModified(1690000000000L)) throw new IOException("Could not set test mtime");
  }

  private static void check(boolean ok, String message) {
    if (!ok) throw new AssertionError(message);
  }

  private PdfResumeCheck() {}
}
