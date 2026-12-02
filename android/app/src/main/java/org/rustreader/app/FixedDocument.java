package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.graphics.pdf.PdfRenderer;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.*;
import java.util.*;
import org.json.*;

// All access, including closing, runs on the activity's one rendering worker.
final class FixedDocument implements Closeable {
  private PdfRenderer pdf;
  private long comic;
  private final Map<Integer, Bitmap> visible = new HashMap<>();
  final int count;
  final String details;
  final String identity;

  FixedDocument(Context context, Uri uri, String kind) throws Exception {
    StringBuilder metadata = new StringBuilder(DocumentAccess.name(context, uri));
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
      } else {
        // Some document providers grant reads on the descriptor but block
        // reopening /proc/self/fd for the path-based archive decoder.
        try {
          comic = Native.openComic(fd.getFd(), "cbz".equals(kind));
        } catch (IOException first) {
          if (!first.getMessage().contains("denied") && !first.getMessage().contains("open"))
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

  Bitmap[] render(int first, int end) throws IOException {
    visible.keySet().removeIf(p -> p < first || p >= end);
    Bitmap[] result = new Bitmap[end - first];
    for (int p = first; p < end; p++) {
      Bitmap page = visible.get(p);
      if (page == null) {
        page = pdf == null ? comicPage(p) : pdfPage(p);
        visible.put(p, page);
      }
      result[p - first] = page;
    }
    return result;
  }

  private Bitmap pdfPage(int index) {
    try (PdfRenderer.Page page = pdf.openPage(index)) {
      float scale = 2000f / Math.max(page.getWidth(), page.getHeight());
      Bitmap bitmap =
          Bitmap.createBitmap(
              Math.max(1, Math.round(page.getWidth() * scale)),
              Math.max(1, Math.round(page.getHeight() * scale)),
              Bitmap.Config.ARGB_8888);
      bitmap.eraseColor(Color.WHITE);
      page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
      return bitmap;
    }
  }

  private Bitmap comicPage(int index) throws IOException {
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
    return bitmap;
  }

  @Override
  public void close() {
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
