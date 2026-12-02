package org.rustreader.app;

import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import java.io.*;
import java.util.Locale;

final class DocumentAccess {
  private static boolean checkedCache;

  static synchronized void cleanStaleCopies(Context context) {
    if (checkedCache) return;
    checkedCache = true;
    File[] stale =
        context
            .getCacheDir()
            .listFiles(
                (dir, name) -> name.startsWith("rustreader-stream-") && name.endsWith(".book"));
    if (stale != null) for (File file : stale) file.delete();
  }

  static String name(Context context, Uri uri) {
    try (Cursor cursor =
        context
            .getContentResolver()
            .query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
      if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) return cursor.getString(0);
    } catch (RuntimeException ignored) {
    }
    String path = uri.getLastPathSegment();
    return path == null ? "Book" : path;
  }

  static String kind(Context context, Uri uri) {
    String name = name(context, uri).toLowerCase(Locale.ROOT);
    for (String extension : new String[] {"epub", "pdf", "cbr", "cbz"})
      if (name.endsWith("." + extension)) return extension;
    String mime = context.getContentResolver().getType(uri);
    if ("application/pdf".equals(mime)) return "pdf";
    if ("application/vnd.comicbook+zip".equals(mime) || "application/x-cbz".equals(mime))
      return "cbz";
    if ("application/vnd.comicbook-rar".equals(mime) || "application/x-cbr".equals(mime))
      return "cbr";
    return "epub";
  }

  static ParcelFileDescriptor open(Context context, Uri uri, boolean requireCopy)
      throws IOException {
    ParcelFileDescriptor descriptor = context.getContentResolver().openFileDescriptor(uri, "r");
    if (descriptor == null) throw new IOException("Provider returned no file descriptor");
    if (!requireCopy) {
      try {
        Os.lseek(descriptor.getFileDescriptor(), 0, OsConstants.SEEK_SET);
        return descriptor;
      } catch (ErrnoException e) {
        if (e.errno != OsConstants.ESPIPE) {
          descriptor.close();
          throw new IOException(e);
        }
      }
    }
    try (InputStream input = new ParcelFileDescriptor.AutoCloseInputStream(descriptor)) {
      File cache = File.createTempFile("rustreader-stream-", ".book", context.getCacheDir());
      try {
        try (OutputStream out = new FileOutputStream(cache)) {
          byte[] buffer = new byte[65536];
          long total = 0;
          int n;
          while ((n = input.read(buffer)) != -1) {
            total += n;
            if (total > 2L * 1024 * 1024 * 1024)
              throw new IOException("Stream exceeds the 2 GiB cache limit");
            out.write(buffer, 0, n);
          }
        }
        return ParcelFileDescriptor.open(cache, ParcelFileDescriptor.MODE_READ_ONLY);
      } finally {
        cache.delete();
      }
    }
  }

  private DocumentAccess() {}
}
