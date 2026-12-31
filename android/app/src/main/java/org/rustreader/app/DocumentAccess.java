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

  // Files and the picker can grant distinct URIs for the same local file.
  static String node(ParcelFileDescriptor fd) {
    if (fd == null) return "";
    try {
      android.system.StructStat st = Os.fstat(fd.getFileDescriptor());
      if (OsConstants.S_ISREG(st.st_mode) && st.st_nlink != 0 && st.st_ino != 0)
        return st.st_dev + ":" + st.st_ino;
    } catch (ErrnoException ignored) {
    }
    return "";
  }

  static String node(Context context, Uri uri) {
    try (ParcelFileDescriptor fd = context.getContentResolver().openFileDescriptor(uri, "r")) {
      return node(fd);
    } catch (IOException | SecurityException unavailable) {
      return "";
    }
  }

  static boolean bindEdited(Context context, Uri uri, String identity, String node) {
    String handle = uri.toString();
    return Positions.aliases(context, handle)
        .edit()
        .putString(handle, identity)
        .putString("node:" + handle, node.isEmpty() ? null : node)
        .commit();
  }

  // Keep the URI as the permission handle; alias only regular, linked files.
  static synchronized String positionKey(Context context, Uri uri, ParcelFileDescriptor fd) {
    String handle = uri.toString();
    String known = Positions.alias(context, handle, handle);
    if (!"content".equals(uri.getScheme())) return known;
    try {
      android.system.StructStat st = Os.fstat(fd.getFileDescriptor());
      if (!OsConstants.S_ISREG(st.st_mode) || st.st_nlink == 0 || st.st_ino == 0) return known;
      String file = "local:" + st.st_dev + ":" + st.st_ino + ":" + st.st_size + ":" + st.st_mtime;
      String node = st.st_dev + ":" + st.st_ino;
      String previous = Positions.aliases(context, handle).getString("node:" + handle, node);
      if (!previous.equals(node)) known = "reused:" + java.util.UUID.randomUUID();
      String key = Positions.alias(context, file, known);
      Positions.aliases(context, file).edit().putString(file, key).apply();
      Positions.aliases(context, handle)
          .edit()
          .putString(handle, key)
          .putString("node:" + handle, node)
          .apply();
      return key;
    } catch (ErrnoException e) {
      return known;
    }
  }

  // An Open-with grant can expire when the file manager closes. A picker
  // grant for the same document may still be available after process death.
  static Uri readableHandle(Context context, Uri uri) {
    if (!"content".equals(uri.getScheme())
        || context.checkUriPermission(
                uri,
                android.os.Process.myPid(),
                android.os.Process.myUid(),
                android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
            == android.content.pm.PackageManager.PERMISSION_GRANTED) return uri;
    String key = Positions.alias(context, uri.toString(), uri.toString());
    for (android.content.UriPermission grant :
        context.getContentResolver().getPersistedUriPermissions()) {
      Uri candidate = grant.getUri();
      if (grant.isReadPermission()
          && key.equals(Positions.alias(context, candidate.toString(), candidate.toString())))
        return candidate;
    }
    return null;
  }

  static boolean sameFile(Context context, Uri a, Uri b) {
    if (a.equals(b)) return true;
    if (java.util.Objects.equals(a.getAuthority(), b.getAuthority())
        && android.provider.DocumentsContract.isDocumentUri(context, a)
        && android.provider.DocumentsContract.isDocumentUri(context, b)
        && android.provider.DocumentsContract.getDocumentId(a)
            .equals(android.provider.DocumentsContract.getDocumentId(b))) return true;
    // A provider can expose one local file under several authorities or URIs.
    try (ParcelFileDescriptor left = context.getContentResolver().openFileDescriptor(a, "r");
        ParcelFileDescriptor right = context.getContentResolver().openFileDescriptor(b, "r")) {
      if (left == null || right == null) return false;
      android.system.StructStat x = Os.fstat(left.getFileDescriptor()),
          y = Os.fstat(right.getFileDescriptor());
      return OsConstants.S_ISREG(x.st_mode)
          && x.st_ino != 0
          && x.st_ino == y.st_ino
          && x.st_dev == y.st_dev;
    } catch (IOException | ErrnoException | SecurityException unavailable) {
      // Write-only destinations may have no readable descriptor.
      return false;
    }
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

  static boolean canRename(Context context, Uri uri) {
    return supports(context, uri, android.provider.DocumentsContract.Document.FLAG_SUPPORTS_RENAME);
  }

  static boolean canWrite(Context context, Uri uri) {
    if ("file".equals(uri.getScheme()) && uri.getPath() != null) {
      File file = new File(uri.getPath());
      return file.isFile() && file.canWrite();
    }
    if (!"content".equals(uri.getScheme())) return false;
    if (android.provider.DocumentsContract.isDocumentUri(context, uri))
      return supports(
          context, uri, android.provider.DocumentsContract.Document.FLAG_SUPPORTS_WRITE);
    return (grantedFlags(context, uri) & android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        != 0;
  }

  private static boolean supports(Context context, Uri uri, int capability) {
    if (!android.provider.DocumentsContract.isDocumentUri(context, uri)
        || context.checkUriPermission(
                uri,
                android.os.Process.myPid(),
                android.os.Process.myUid(),
                android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            != android.content.pm.PackageManager.PERMISSION_GRANTED) return false;
    String flags = android.provider.DocumentsContract.Document.COLUMN_FLAGS;
    try (Cursor row =
        context.getContentResolver().query(uri, new String[] {flags}, null, null, null)) {
      return row != null && row.moveToFirst() && (row.getLong(0) & capability) != 0;
    } catch (RuntimeException e) {
      return false;
    }
  }

  static int grantedFlags(Context context, Uri uri) {
    int flags = android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION;
    int write = android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    if (context.checkUriPermission(
            uri, android.os.Process.myPid(), android.os.Process.myUid(), write)
        == android.content.pm.PackageManager.PERMISSION_GRANTED) flags |= write;
    return flags;
  }

  static android.content.Intent picker() {
    return new android.content.Intent(android.content.Intent.ACTION_OPEN_DOCUMENT)
        .addCategory(android.content.Intent.CATEGORY_OPENABLE)
        .setType("*/*")
        .addFlags(
            android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION
                | android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                | android.content.Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
  }

  static android.content.Intent picker(Uri initial) {
    return picker().putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI, initial);
  }

  static boolean retain(Context context, Uri uri) {
    int flags = grantedFlags(context, uri);
    try {
      context.getContentResolver().takePersistableUriPermission(uri, flags);
      return true;
    } catch (SecurityException unavailable) {
      // A provider can give temporary write access alongside a persistent read grant.
      if ((flags & android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION) != 0) {
        try {
          context
              .getContentResolver()
              .takePersistableUriPermission(
                  uri, android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);
          return true;
        } catch (SecurityException ignored) {
          // A new document URI may require a new grant from the picker.
        }
      }
      return false;
    }
  }

  static String kind(Context context, Uri uri, String displayName) {
    String name = displayName.toLowerCase(Locale.ROOT);
    if (name.endsWith(".md") || name.endsWith(".markdown")) return "markdown";
    for (String extension : new String[] {"epub", "pdf", "cbr", "cbz"})
      if (name.endsWith("." + extension)) return extension;
    String mime = context.getContentResolver().getType(uri);
    if ("text/markdown".equals(mime) || "text/x-markdown".equals(mime)) return "markdown";
    if ("application/pdf".equals(mime)) return "pdf";
    if ("application/vnd.comicbook+zip".equals(mime) || "application/x-cbz".equals(mime))
      return "cbz";
    if ("application/vnd.comicbook-rar".equals(mime) || "application/x-cbr".equals(mime))
      return "cbr";
    return "epub";
  }

  static ParcelFileDescriptor open(Context context, Uri uri) throws IOException {
    ParcelFileDescriptor descriptor = context.getContentResolver().openFileDescriptor(uri, "r");
    if (descriptor == null) throw new IOException("Provider returned no file descriptor");
    try {
      Os.lseek(descriptor.getFileDescriptor(), 0, OsConstants.SEEK_SET);
      return descriptor;
    } catch (ErrnoException e) {
      if (e.errno != OsConstants.ESPIPE) {
        descriptor.close();
        throw new IOException(e);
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
