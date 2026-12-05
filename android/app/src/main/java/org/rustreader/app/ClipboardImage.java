package org.rustreader.app;

import android.content.*;
import android.database.*;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.*;
import java.util.UUID;

/** Grants clipboard readers access only to individually named, rendered PNGs. */
public final class ClipboardImage extends ContentProvider {
  private static final String AUTHORITY = "org.rustreader.app.clipboard";

  private static File directory(Context context) {
    return new File(context.getCacheDir(), "clipboard-images");
  }

  static synchronized File create(Context context) throws IOException {
    File dir = directory(context);
    if (!dir.isDirectory() && !dir.mkdirs())
      throw new IOException("Image clipboard cache is unavailable");
    File[] files = dir.listFiles();
    if (files != null && files.length >= 8) {
      java.util.Arrays.sort(files, java.util.Comparator.comparingLong(File::lastModified));
      for (int i = 0; i <= files.length - 8; i++) files[i].delete();
    }
    return new File(dir, UUID.randomUUID() + ".png");
  }

  static void copy(Context context, File file, String label) {
    Uri uri =
        new Uri.Builder().scheme("content").authority(AUTHORITY).appendPath(file.getName()).build();
    android.content.ClipboardManager clipboard =
        context.getSystemService(android.content.ClipboardManager.class);
    clipboard.setPrimaryClip(ClipData.newUri(context.getContentResolver(), label, uri));
    if (android.os.Build.VERSION.SDK_INT < 33)
      android.widget.Toast.makeText(context, "Image copied", android.widget.Toast.LENGTH_SHORT)
          .show();
  }

  static void figure(android.app.Activity activity, File png, String caption, String source) {
    android.widget.LinearLayout form = new android.widget.LinearLayout(activity);
    form.setOrientation(android.widget.LinearLayout.VERTICAL);
    android.widget.ImageView image = new android.widget.ImageView(activity);
    android.graphics.BitmapFactory.Options options = new android.graphics.BitmapFactory.Options();
    options.inJustDecodeBounds = true;
    android.graphics.BitmapFactory.decodeFile(png.getPath(), options);
    options.inSampleSize =
        Math.max(1, Integer.highestOneBit(Math.max(options.outHeight, options.outWidth) / 512));
    options.inJustDecodeBounds = false;
    image.setImageBitmap(android.graphics.BitmapFactory.decodeFile(png.getPath(), options));
    form.addView(
        image,
        new android.widget.LinearLayout.LayoutParams(
            -1, activity.getResources().getDisplayMetrics().heightPixels / 4));
    android.widget.EditText edit = new android.widget.EditText(activity);
    edit.setHint("Caption");
    edit.setText(caption);
    edit.setMaxLines(5);
    form.addView(edit);
    android.widget.TextView ref = new android.widget.TextView(activity);
    ref.setText(source);
    form.addView(ref);
    new android.app.AlertDialog.Builder(activity)
        .setTitle("Copy figure with source")
        .setView(form)
        .setNegativeButton("Cancel", null)
        .setPositiveButton(
            "Copy",
            (d, w) -> {
              Uri uri =
                  new Uri.Builder()
                      .scheme("content")
                      .authority(AUTHORITY)
                      .appendPath(png.getName())
                      .build();
              String text = edit.getText().toString().trim() + "\n" + source;
              String html =
                  "<figure><img src='"
                      + uri
                      + "'><figcaption>"
                      + android.text.TextUtils.htmlEncode(text).replace("\n", "<br>")
                      + "</figcaption></figure>";
              ClipData clip =
                  new ClipData(
                      "Figure with source",
                      new String[] {"text/html", "text/plain", "image/png"},
                      new ClipData.Item(text, html, null, uri));
              activity.getSystemService(ClipboardManager.class).setPrimaryClip(clip);
            })
        .show();
  }

  private File image(Uri uri) {
    String name = uri.getLastPathSegment();
    if (!AUTHORITY.equals(uri.getAuthority())
        || uri.getPathSegments().size() != 1
        || name == null
        || !name.matches("[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}\\.png"))
      throw new IllegalArgumentException("Invalid clipboard image");
    return new File(directory(getContext()), name);
  }

  public boolean onCreate() {
    return true;
  }

  public String getType(Uri uri) {
    image(uri);
    return "image/png";
  }

  public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
    if (!"r".equals(mode)) throw new FileNotFoundException("Clipboard images are read only");
    return ParcelFileDescriptor.open(image(uri), ParcelFileDescriptor.MODE_READ_ONLY);
  }

  public Cursor query(Uri uri, String[] columns, String selection, String[] args, String order) {
    File f = image(uri);
    String[] projection =
        columns != null
            ? columns
            : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
    MatrixCursor c = new MatrixCursor(projection);
    if (f.isFile()) {
      MatrixCursor.RowBuilder row = c.newRow();
      for (String col : projection)
        row.add(
            OpenableColumns.SIZE.equals(col)
                ? f.length()
                : OpenableColumns.DISPLAY_NAME.equals(col) ? f.getName() : null);
    }
    return c;
  }

  public Uri insert(Uri uri, ContentValues values) {
    throw new UnsupportedOperationException();
  }

  public int update(Uri uri, ContentValues values, String s, String[] a) {
    throw new UnsupportedOperationException();
  }

  public int delete(Uri uri, String s, String[] a) {
    throw new UnsupportedOperationException();
  }
}
