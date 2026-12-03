package org.rustreader.app;

import android.content.ComponentCallbacks2;
import android.content.Context;
import android.content.res.Configuration;
import android.os.ParcelFileDescriptor;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;

// Keep one screen-sized PDF spread available for a quick activity reopen.
// The caller has already reopened the document and verified its permission.
final class PdfResume implements ComponentCallbacks2 {
  private static final PdfResume INSTANCE = new PdfResume();
  private static final long LIMIT = Math.min(8L << 20, Runtime.getRuntime().maxMemory() / 32);
  private boolean registered;
  private String revision;
  private int first, width, fitHeight;
  private float zoom;
  private FixedDocument.PageImage[] pages;

  static String revision(Context context, ParcelFileDescriptor fd, String identity) {
    // Android 8.0 exposes only whole-second timestamps for the descriptor.
    if (android.os.Build.VERSION.SDK_INT < 27) return null;
    try {
      StructStat st = Os.fstat(fd.getFileDescriptor());
      if (!OsConstants.S_ISREG(st.st_mode) || st.st_nlink == 0 || st.st_ino == 0) return null;
      if (st.st_mtim.tv_nsec == 0 && st.st_ctim.tv_nsec == 0) return null;
      synchronized (INSTANCE) {
        if (!INSTANCE.registered) {
          context.getApplicationContext().registerComponentCallbacks(INSTANCE);
          INSTANCE.registered = true;
        }
      }
      return identity
          + "|"
          + st.st_dev
          + ":"
          + st.st_ino
          + ":"
          + st.st_size
          + ":"
          + st.st_mtim.tv_sec
          + ":"
          + st.st_mtim.tv_nsec
          + ":"
          + st.st_ctim.tv_sec
          + ":"
          + st.st_ctim.tv_nsec;
    } catch (ErrnoException e) {
      return null;
    }
  }

  static FixedDocument.PageImage[] restore(
      String key, int start, int end, int w, int h, float level) {
    synchronized (INSTANCE) {
      if (key == null
          || !key.equals(INSTANCE.revision)
          || INSTANCE.pages == null
          || start != INSTANCE.first
          || end - start != INSTANCE.pages.length
          || w != INSTANCE.width
          || h != INSTANCE.fitHeight
          || level != INSTANCE.zoom) return null;
      return INSTANCE.pages.clone();
    }
  }

  static void keep(
      String key, int start, int w, int h, float level, FixedDocument.PageImage[] images) {
    synchronized (INSTANCE) {
      INSTANCE.pages = null;
      INSTANCE.revision = null;
      if (key == null || images.length != 2) return;
      long bytes = 0;
      for (FixedDocument.PageImage page : images) {
        if (page.bitmap == null) return;
        bytes += page.bitmap.getAllocationByteCount();
      }
      if (bytes > LIMIT) return;
      INSTANCE.first = start;
      INSTANCE.width = w;
      INSTANCE.fitHeight = h;
      INSTANCE.zoom = level;
      INSTANCE.pages = images.clone();
      INSTANCE.revision = key;
    }
  }

  @Override
  public synchronized void onLowMemory() {
    pages = null;
    revision = null;
  }

  @Override
  public void onTrimMemory(int level) {
    if (level != TRIM_MEMORY_UI_HIDDEN && level >= TRIM_MEMORY_RUNNING_LOW) onLowMemory();
  }

  @Override
  public void onConfigurationChanged(Configuration configuration) {}

  private PdfResume() {}
}
