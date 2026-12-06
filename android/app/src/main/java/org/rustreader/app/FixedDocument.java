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
  private String revision;
  private final File cacheRoot;
  private ParcelFileDescriptor textDescriptor;
  private long comic;

  // Logical page dimensions stay independent of the current raster resolution.
  static final class PageImage {
    final Bitmap bitmap;
    final float width, height;
    final float[] crop;

    private PageImage(PageImage source, float[] crop) {
      this.bitmap = source.bitmap;
      this.crop = crop;
      this.width = source.width * (crop[2] - crop[0]);
      this.height = source.height * (crop[3] - crop[1]);
    }

    PageImage(Bitmap bitmap, float width, float height) {
      this.crop = null;
      this.bitmap = bitmap;
      this.width = width;
      this.height = height;
    }
  }

  // Keep only normalized bounds after the page bitmap leaves the render cache.
  private final android.util.SparseArray<float[]> margins = new android.util.SparseArray<>();

  PageImage[] cropped(int first, PageImage[] original, float padding) {
    for (int i = 0; i < original.length; i++) {
      int page = first + i;
      Bitmap src = original[i].bitmap;
      if (src == null || margins.get(page) != null) continue;
      float scale = Math.min(1f, 384f / Math.max(src.getWidth(), src.getHeight()));
      int w = Math.max(1, Math.round(src.getWidth() * scale)),
          h = Math.max(1, Math.round(src.getHeight() * scale));
      Bitmap sample = Bitmap.createScaledBitmap(src, w, h, true);
      int[] pixels = new int[w * h];
      sample.getPixels(pixels, 0, w, 0, 0, w, h);
      if (sample != src) sample.recycle();
      margins.put(page, Native.contentBounds(w, h, pixels));
    }
    PageImage[] result = original.clone();
    for (int i = 0; i < result.length; i++) {
      int page = first + i;
      float[] bounds = margins.get(page);
      if (bounds != null && original[i].bitmap != null) {
        result[i] =
            new PageImage(
                original[i],
                Native.readingBounds(
                    bounds, columnWidth(page, page - 1), columnWidth(page, page + 1), padding));
      }
    }
    return result;
  }

  private float columnWidth(int page, int neighbor) {
    float[] b = margins.get(neighbor);
    return pdf != null
            && b != null
            && Objects.equals(dimensions.get(page), dimensions.get(neighbor))
        ? b[2] - b[0]
        : 0f;
  }

  private final Map<Integer, PageImage> visible = new HashMap<>();
  private final Map<Integer, Size> dimensions = new HashMap<>();
  final int count;
  String name;
  JSONArray fields;
  boolean deferredFields;
  final String identity, node;

  FixedDocument(Context context, Uri uri) throws Exception {
    cacheRoot = context.getCacheDir();
    name = DocumentAccess.name(context, uri);
    String kind = DocumentAccess.kind(context, uri, name);
    JSONArray metadata = new JSONArray();
    try (ParcelFileDescriptor fd = DocumentAccess.open(context, uri)) {
      identity = DocumentAccess.positionKey(context, uri, fd);
      node = DocumentAccess.node(fd);
      if ("pdf".equals(kind)) {
        ParcelFileDescriptor owned = ParcelFileDescriptor.dup(fd.getFileDescriptor());
        try {
          pdf = new PdfRenderer(owned);
        } catch (Exception e) {
          owned.close();
          throw e;
        }
        count = pdf.getPageCount();
        revision = PdfResume.revision(context, fd, identity);
        textDescriptor = ParcelFileDescriptor.dup(fd.getFileDescriptor());
      } else {
        comic =
            Native.openComic(
                fd.getFd(), "cbz".equals(kind), context.getCacheDir().getAbsolutePath());
        JSONObject info = new JSONObject(Native.comicInfo(comic, false));
        deferredFields = info.optBoolean("pending");
        count = info.getInt("count");
        metadata = info.getJSONArray("fields");
      }
      if (count < 1) throw new IOException("No pages in this document");
    } catch (Exception e) {
      close();
      throw e;
    }
    fields = metadata;
  }

  PageImage[] render(int first, int end, int width, int height, float zoom, boolean fitPage)
      throws IOException {
    return render(first, end, width, height, zoom, fitPage, false);
  }

  PageImage[] render(
      int first, int end, int width, int height, float zoom, boolean fitPage, boolean continuous)
      throws IOException {
    try {
      PdfRasterCache disk = null;
      if (pdf != null && revision != null) {
        int fitHeight = fitPage ? height : 0;
        disk =
            new PdfRasterCache(cacheRoot, revision, first, end, width, fitHeight, zoom, continuous);
        PageImage[] saved =
            continuous ? null : PdfResume.restore(revision, first, end, width, fitHeight, zoom);
        if (saved == null) saved = disk.load(end - first);
        if (saved != null) {
          visible.clear();
          for (int i = 0; i < saved.length; i++) {
            PageImage page = saved[i];
            dimensions.put(first + i, new Size((int) page.width, (int) page.height));
            visible.put(first + i, page);
          }
          return saved;
        }
      }
      long start = android.os.SystemClock.elapsedRealtime();
      PageImage[] images = renderPages(first, end, width, height, zoom, fitPage, continuous);
      if (pdf != null && !continuous)
        PdfResume.keep(revision, first, width, fitPage ? height : 0, zoom, images);
      if (disk != null && android.os.SystemClock.elapsedRealtime() - start >= 300)
        disk.store(images);
      return images;
    } catch (IOException | RuntimeException failure) {
      // Preserve printed page numbers and a readable facing page if a member
      // is missing or damaged. Only this recovery path decodes pages separately.
      if (end == first + 1) return new PageImage[] {unavailable(first)};
      PageImage[] pages = new PageImage[end - first];
      for (int page = first; page < end; page++) {
        try {
          pages[page - first] =
              renderPages(
                  page,
                  page + 1,
                  continuous ? width : Math.max(1, width / pages.length),
                  height,
                  zoom,
                  fitPage,
                  continuous)[0];
        } catch (IOException | RuntimeException unreadable) {
          pages[page - first] = unavailable(page);
        }
      }
      return pages;
    }
  }

  private PageImage unavailable(int page) {
    Size size = dimensions.get(page);
    if (size == null) size = new Size(612, 792);
    return new PageImage(null, logicalWidth(size), logicalHeight(size));
  }

  private PageImage[] renderPages(
      int first, int end, int width, int height, float zoom, boolean fitPage, boolean continuous)
      throws IOException {
    visible.keySet().removeIf(p -> p < first || p >= end);
    PageImage[] result = new PageImage[end - first];
    byte[][] sources = new byte[result.length][];
    PdfRenderer.Page opened = null;
    try {
      float totalWidth = 0, tallest = 0;
      for (int p = first; p < end; p++) {
        Size size = dimensions.get(p);
        if (size == null) {
          if (pdf != null) {
            opened = pdf.openPage(p);
            size = new Size(opened.getWidth(), opened.getHeight());
            // The final measured handle can be rendered first, after the spread's
            // scale is known. Reopening it would parse the same page content twice.
            if (p != end - 1) {
              opened.close();
              opened = null;
            }
          } else {
            byte[] data = Native.comicPage(comic, p);
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            BitmapFactory.decodeByteArray(data, 0, data.length, options);
            if (options.outWidth <= 0 || options.outHeight <= 0)
              throw new IOException("Unsupported comic image on page " + (p + 1));
            size = new Size(options.outWidth, options.outHeight);
            if (result.length == 1 || data.length <= 4 * 1024 * 1024) sources[p - first] = data;
          }
          dimensions.put(p, size);
        }
        totalWidth += logicalWidth(size);
        tallest = Math.max(tallest, logicalHeight(size));
      }
      float scale = (float) width / totalWidth;
      if (fitPage) scale = Math.min(scale, height / tallest);
      scale *= zoom;
      long pixels = Math.min(8_000_000L, Runtime.getRuntime().maxMemory() / 20) / result.length;
      for (int slot = 0; slot < result.length; slot++) {
        int p = pdf == null ? first + slot : end - 1 - slot;
        Size size = dimensions.get(p);
        float pageScale = scale;
        if (continuous) {
          pageScale = width / logicalWidth(size);
          if (fitPage) pageScale = Math.min(pageScale, height / logicalHeight(size));
          pageScale *= zoom;
        }
        float sourceScale = pageScale * logicalHeight(size) / size.getHeight();
        sourceScale =
            Math.min(
                sourceScale,
                (float) Math.sqrt(pixels / ((double) size.getWidth() * size.getHeight())));
        sourceScale = Math.min(sourceScale, 4096f / Math.max(size.getWidth(), size.getHeight()));
        int w = Math.max(1, Math.round(size.getWidth() * sourceScale));
        int h = Math.max(1, Math.round(size.getHeight() * sourceScale));
        PageImage prior = visible.get(p);
        PageImage page;
        if (pdf == null) page = comicPage(p, size, w, h, pixels, sources[p - first], prior);
        else if (prior != null
            && prior.bitmap.getWidth() >= w
            && prior.bitmap.getHeight() >= h
            && fits(prior.bitmap, pixels)) page = prior;
        else {
          if (opened == null) opened = pdf.openPage(p);
          Bitmap bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
          bitmap.eraseColor(Color.WHITE);
          opened.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
          bitmap.prepareToDraw();
          page = new PageImage(bitmap, size.getWidth(), size.getHeight());
        }
        if (opened != null) {
          opened.close();
          opened = null;
        }
        visible.put(p, page);
        result[p - first] = page;
      }
    } finally {
      if (opened != null) opened.close();
    }
    return result;
  }

  private float logicalWidth(Size size) {
    return pdf != null ? size.getWidth() : 1000f * size.getWidth() / size.getHeight();
  }

  private float logicalHeight(Size size) {
    return pdf != null ? size.getHeight() : 1000f;
  }

  private static boolean fits(Bitmap bitmap, long pixels) {
    return (long) bitmap.getWidth() * bitmap.getHeight() <= pixels;
  }

  private PageImage comicPage(
      int index, Size size, int targetW, int targetH, long pixels, byte[] data, PageImage prior)
      throws IOException {
    int w = size.getWidth(), h = size.getHeight(), sample = 1;
    while (w / (2L * sample) >= targetW && h / (2L * sample) >= targetH) sample *= 2;
    while (((w + (long) sample - 1) / sample) * ((h + (long) sample - 1) / sample) > pixels
        || Math.max(w, h) / (long) sample > 4096) sample *= 2;
    if (prior != null
        && prior.bitmap.getWidth() >= Math.max(1, w / sample)
        && prior.bitmap.getHeight() >= Math.max(1, h / sample)
        && fits(prior.bitmap, pixels)) return prior;
    if (data == null) data = Native.comicPage(comic, index);
    BitmapFactory.Options options = new BitmapFactory.Options();
    options.inSampleSize = sample;
    Bitmap bitmap = BitmapFactory.decodeByteArray(data, 0, data.length, options);
    if (bitmap == null) throw new IOException("Could not decode comic page " + (index + 1));
    bitmap.prepareToDraw();
    return new PageImage(bitmap, logicalWidth(size), logicalHeight(size));
  }

  Bitmap thumbnail(int index, int edge) throws IOException {
    if (pdf != null) {
      try (PdfRenderer.Page page = pdf.openPage(index)) {
        float scale = (float) edge / Math.max(page.getWidth(), page.getHeight());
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
    byte[] data = Native.comicPage(comic, index);
    BitmapFactory.Options options = new BitmapFactory.Options();
    options.inJustDecodeBounds = true;
    BitmapFactory.decodeByteArray(data, 0, data.length, options);
    if (options.outWidth < 1 || options.outHeight < 1) throw new IOException("Unreadable page");
    options.inJustDecodeBounds = false;
    options.inSampleSize = 1;
    while (Math.max(options.outWidth, options.outHeight) / options.inSampleSize > edge)
      options.inSampleSize *= 2;
    Bitmap image = BitmapFactory.decodeByteArray(data, 0, data.length, options);
    if (image == null) throw new IOException("Unreadable page");
    return image;
  }

  JSONArray readComicDetails() throws Exception {
    return new JSONObject(Native.comicInfo(comic, true)).getJSONArray("fields");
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
