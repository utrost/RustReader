package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.graphics.pdf.PdfRenderer;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.util.Size;
import java.io.*;
import java.util.*;
import org.json.*;

// All access, including closing, runs on the activity's one rendering worker.
final class FixedDocument implements Closeable {
  private PdfRenderer pdf;
  private ParcelFileDescriptor textDescriptor;
  private long comic;

  // Logical page dimensions stay independent of the current raster resolution.
  static final class PageImage {
    final Bitmap bitmap;
    final float width, height;

    PageImage(Bitmap bitmap, float width, float height) {
      this.bitmap = bitmap;
      this.width = width;
      this.height = height;
    }
  }

  private final Map<Integer, PageImage> visible = new HashMap<>();
  private final Map<Integer, Size> dimensions = new HashMap<>();
  final int count;
  final String details, name;
  final String identity;

  FixedDocument(Context context, Uri uri) throws Exception {
    name = DocumentAccess.name(context, uri);
    String kind = DocumentAccess.kind(context, uri, name);
    StringBuilder metadata = new StringBuilder(name);
    try (ParcelFileDescriptor fd = DocumentAccess.open(context, uri, false)) {
      identity = DocumentAccess.positionKey(context, uri, fd);
      if ("pdf".equals(kind)) {
        ParcelFileDescriptor owned = ParcelFileDescriptor.dup(fd.getFileDescriptor());
        try {
          pdf = new PdfRenderer(owned);
        } catch (Exception e) {
          owned.close();
          throw e;
        }
        count = pdf.getPageCount();
        textDescriptor = ParcelFileDescriptor.dup(fd.getFileDescriptor());
      } else {
        // Some document providers grant reads on the descriptor but block
        // reopening /proc/self/fd for the path-based archive decoder.
        boolean zip = "cbz".equals(kind);
        try {
          comic = Native.openComic(fd.getFd(), zip);
        } catch (IOException first) {
          if (zip
              || (!first.getMessage().contains("denied") && !first.getMessage().contains("open")))
            throw first;
          try (ParcelFileDescriptor cached = DocumentAccess.open(context, uri, true)) {
            comic = Native.openComic(cached.getFd(), "cbz".equals(kind));
          }
        }
        JSONObject info = new JSONObject(Native.comicInfo(comic));
        count = info.getInt("count");
        JSONArray fields = info.getJSONArray("fields");
        for (int i = 0; i < fields.length(); i++) {
          JSONArray f = fields.getJSONArray(i);
          metadata.append("\n\n").append(f.getString(0)).append("\n").append(f.getString(1));
        }
      }
      if (count < 1) throw new IOException("No pages in this document");
    } catch (Exception e) {
      close();
      throw e;
    }
    details = metadata.append("\n\nPages\n").append(count).toString();
  }

  PageImage[] render(int first, int end, int width, int height, float zoom, boolean fitPage)
      throws IOException {
    visible.keySet().removeIf(p -> p < first || p >= end);
    PageImage[] result = new PageImage[end - first];
    float scale = 1;
    if (pdf != null) {
      int totalWidth = 0, tallest = 0;
      for (int p = first; p < end; p++) {
        Size size = dimensions.get(p);
        if (size == null) {
          try (PdfRenderer.Page page = pdf.openPage(p)) {
            size = new Size(page.getWidth(), page.getHeight());
            dimensions.put(p, size);
          }
        }
        totalWidth += size.getWidth();
        tallest = Math.max(tallest, size.getHeight());
      }
      scale = (float) width / totalWidth;
      if (fitPage) scale = Math.min(scale, (float) height / tallest);
      scale *= zoom;
    }
    for (int p = first; p < end; p++) {
      PageImage prior = visible.get(p);
      PageImage page =
          pdf == null
              ? (prior != null ? prior : comicPage(p))
              : pdfPage(p, scale, result.length, prior);
      visible.put(p, page);
      result[p - first] = page;
    }
    return result;
  }

  private PageImage pdfPage(int index, float scale, int pageCount, PageImage prior) {
    Size size = dimensions.get(index);
    int pw = size.getWidth(), ph = size.getHeight();
    // Bound a visible spread to 20% of the heap and at most eight megapixels.
    long pixels = Math.min(8_000_000L, Runtime.getRuntime().maxMemory() / 20) / pageCount;
    scale = Math.min(scale, (float) Math.sqrt(pixels / ((double) pw * ph)));
    scale = Math.min(scale, 4096f / Math.max(pw, ph));
    int width = Math.max(1, Math.round(pw * scale));
    int height = Math.max(1, Math.round(ph * scale));
    if (prior != null
        && prior.bitmap.getWidth() >= width
        && prior.bitmap.getHeight() >= height
        && (long) prior.bitmap.getWidth() * prior.bitmap.getHeight() <= pixels) return prior;
    try (PdfRenderer.Page page = pdf.openPage(index)) {
      Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
      bitmap.eraseColor(Color.WHITE);
      page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
      return new PageImage(bitmap, pw, ph);
    }
  }

  private PageImage comicPage(int index) throws IOException {
    byte[] bytes = Native.comicPage(comic, index);
    BitmapFactory.Options options = new BitmapFactory.Options();
    options.inJustDecodeBounds = true;
    BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
    if (options.outWidth <= 0 || options.outHeight <= 0)
      throw new IOException("Unsupported comic image on page " + (index + 1));
    options.inJustDecodeBounds = false;
    options.inSampleSize = 1;
    while (Math.max(options.outWidth, options.outHeight) / options.inSampleSize > 2560)
      options.inSampleSize *= 2;
    Bitmap bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
    if (bitmap == null) throw new IOException("Could not decode comic page " + (index + 1));
    // Scans can have different resolutions on facing pages. Give them the
    // same physical height while preserving each page's aspect ratio.
    return new PageImage(bitmap, 1000f * bitmap.getWidth() / bitmap.getHeight(), 1000);
  }

  ParcelFileDescriptor takeTextDescriptor() {
    ParcelFileDescriptor result = textDescriptor;
    textDescriptor = null;
    return result;
  }

  @Override
  public void close() {
    if (textDescriptor != null) {
      try {
        textDescriptor.close();
      } catch (IOException ignored) {
      }
      textDescriptor = null;
    }
    visible.clear();
    if (pdf != null) {
      pdf.close();
      pdf = null;
    }
    if (comic != 0) {
      Native.close(comic);
      comic = 0;
    }
  }
}
