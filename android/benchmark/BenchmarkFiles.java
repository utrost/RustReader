package org.rustreader.app;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.*;

// A separate-package provider models file-manager grants and stream-only
// storage. Only explicitly staged, fixed-name test documents are accessible.
public final class BenchmarkFiles extends ContentProvider {
  static boolean allowed(String name) {
    return name != null && name.matches("benchmark(?:-[1-5])?\\.(?:epub|pdf|cbz|cbr)");
  }

  private File file(Uri uri) {
    String name = uri.getLastPathSegment();
    if (!allowed(name) || uri.getPathSegments().size() != 2)
      throw new IllegalArgumentException("Invalid benchmark document");
    return new File(getContext().getExternalFilesDir(null), name);
  }

  @Override
  public boolean onCreate() {
    return true;
  }

  @Override
  public String getType(Uri uri) {
    String name = file(uri).getName();
    if (name.endsWith(".epub")) return "application/epub+zip";
    if (name.endsWith(".pdf")) return "application/pdf";
    if (name.endsWith(".cbz")) return "application/vnd.comicbook+zip";
    return "application/vnd.comicbook-rar";
  }

  @Override
  public Cursor query(Uri uri, String[] projection, String sel, String[] args, String sort) {
    File file = file(uri);
    String[] cols =
        projection != null
            ? projection
            : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
    MatrixCursor cursor = new MatrixCursor(cols);
    MatrixCursor.RowBuilder row = cursor.newRow();
    for (String col : cols)
      row.add(
          OpenableColumns.SIZE.equals(col)
              ? file.length()
              : OpenableColumns.DISPLAY_NAME.equals(col) ? file.getName() : null);
    return cursor;
  }

  @Override
  public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
    if (!"r".equals(mode)) throw new FileNotFoundException("Read-only");
    File file = file(uri);
    if (!file.isFile())
      throw new FileNotFoundException(
          "Stage " + file.getName() + " in the benchmark app's external files");
    if ("seek".equals(uri.getPathSegments().get(0)))
      return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    if (!"pipe".equals(uri.getPathSegments().get(0)))
      throw new FileNotFoundException("Choose seek or pipe");
    return openPipeHelper(
        uri,
        getType(uri),
        null,
        file,
        (output, u, mime, options, source) -> {
          try (InputStream in = new FileInputStream(source);
              OutputStream out = new ParcelFileDescriptor.AutoCloseOutputStream(output)) {
            byte[] buffer = new byte[65536];
            int n;
            while ((n = in.read(buffer)) != -1) out.write(buffer, 0, n);
          } catch (IOException ignored) {
            /* The receiving reader can close early. */
          }
        });
  }

  @Override
  public Uri insert(Uri uri, ContentValues vals) {
    throw new UnsupportedOperationException();
  }

  @Override
  public int delete(Uri uri, String where, String[] args) {
    throw new UnsupportedOperationException();
  }

  @Override
  public int update(Uri uri, ContentValues vals, String where, String[] args) {
    throw new UnsupportedOperationException();
  }
}
