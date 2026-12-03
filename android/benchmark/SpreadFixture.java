package org.rustreader.app;

import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.pdf.PdfDocument;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

// A solid color per page lets the tablet test verify the actual reading order.
final class SpreadFixture {
  static final int[] COLORS = {Color.RED, Color.GREEN, Color.BLUE, Color.YELLOW};

  static void write(File file, boolean pdf) throws IOException {
    if (pdf) {
      PdfDocument document = new PdfDocument();
      try (FileOutputStream out = new FileOutputStream(file)) {
        for (int i = 0; i < COLORS.length; i++) {
          PdfDocument.Page page =
              document.startPage(new PdfDocument.PageInfo.Builder(300, 450, i + 1).create());
          page.getCanvas().drawColor(COLORS[i]);
          document.finishPage(page);
        }
        document.writeTo(out);
      } finally {
        document.close();
      }
    } else {
      try (ZipOutputStream zip = new ZipOutputStream(new FileOutputStream(file))) {
        int[] names = {1, 2, 10, 11};
        for (int i = COLORS.length - 1; i >= 0; i--) {
          zip.putNextEntry(new ZipEntry("pages/" + names[i] + ".png"));
          Bitmap page = Bitmap.createBitmap(100, 150, Bitmap.Config.ARGB_8888);
          page.eraseColor(COLORS[i]);
          if (!page.compress(Bitmap.CompressFormat.PNG, 100, zip))
            throw new IOException("PNG write failed");
          zip.closeEntry();
          page.recycle();
        }
      }
    }
  }

  private SpreadFixture() {}
}
