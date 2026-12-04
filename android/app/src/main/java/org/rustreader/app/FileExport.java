package org.rustreader.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

// Hold the export outside the Activity bundle while the system file picker is open.
final class FileExport {
  static final int REQUEST = 42;
  private final Activity activity;
  private File pending;
  private boolean preparing;

  FileExport(Activity activity, Bundle state) {
    this.activity = activity;
    String name = state == null ? null : state.getString("notesExport");
    if (name != null
        && name.equals(new File(name).getName())
        && (name.startsWith("notes-") && name.endsWith(".md")
            || name.startsWith("extract-") && name.endsWith(".tmp")))
      pending = new File(activity.getCacheDir(), name);
  }

  void save(Bundle state) {
    if (pending != null) state.putString("notesExport", pending.getName());
  }

  void start(String filename, String markdown) {
    if (preparing || pending != null) return;
    try {
      pending = File.createTempFile("notes-", ".md", activity.getCacheDir());
      Files.write(pending.toPath(), markdown.getBytes(StandardCharsets.UTF_8));
      choose(filename + " notes.md", "text/markdown");
    } catch (IOException | android.content.ActivityNotFoundException e) {
      if (pending != null) pending.delete();
      pending = null;
      Toast.makeText(activity, "Could not start export: " + e.getMessage(), Toast.LENGTH_LONG)
          .show();
    }
  }

  private void choose(String name, String mime) {
    activity.startActivityForResult(
        new Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(mime)
            .putExtra(Intent.EXTRA_TITLE, name),
        REQUEST);
  }

  static String name(String file, String item) {
    int dot = file.lastIndexOf('.');
    String stem = dot > 0 ? file.substring(0, dot) : file;
    StringBuilder safe = new StringBuilder();
    stem.codePoints()
        .limit(48)
        .forEach(
            c ->
                safe.appendCodePoint(
                    Character.isLetterOrDigit(c) || c == ' ' || c == '-' || c == '_' ? c : '_'));
    return safe + " - " + item;
  }

  void metadata(java.util.concurrent.Executor worker, Uri uri, String filename, boolean pdf) {
    extract(worker, name(filename, "metadata"), target -> {
      try (android.os.ParcelFileDescriptor fd = DocumentAccess.open(activity, uri, false)) {
        File library = new File(activity.getApplicationInfo().nativeLibraryDir, "libpdfium.so");
        Native.writeMetadata(fd.getFd(), pdf, filename, library.getAbsolutePath(), target.getAbsolutePath());
        return "json";
      }
    });
  }

  interface Source {
    String write(File destination) throws IOException;
  }

  void extract(java.util.concurrent.Executor worker, String basename, Source source) {
    if (preparing || pending != null) return;
    preparing = true;
    worker.execute(
        () -> {
          File file = null;
          try {
            file = File.createTempFile("extract-", ".tmp", activity.getCacheDir());
            String ext = source.write(file);
            String mime =
                ext.equals("txt")
                    ? "text/plain"
                    : android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
            final File ready = file;
            activity.runOnUiThread(
                () -> {
                  preparing = false;
                  if (activity.isDestroyed() || activity.isFinishing()) {
                    ready.delete();
                    return;
                  }
                  pending = ready;
                  try {
                    choose(basename + "." + ext, mime == null ? "application/octet-stream" : mime);
                  } catch (android.content.ActivityNotFoundException e) {
                    ready.delete();
                    pending = null;
                    Toast.makeText(activity, "No file picker available", Toast.LENGTH_LONG).show();
                  }
                });
          } catch (IOException e) {
            if (file != null) file.delete();
            activity.runOnUiThread(
                () -> {
                  preparing = false;
                  if (!activity.isDestroyed())
                    Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                });
          }
        });
  }

  void finish(Uri destination, Uri source) {
    File file = pending;
    pending = null;
    if (file == null) return;
    if (source != null && source.equals(destination)) {
      file.delete();
      Toast.makeText(activity, "Choose a different file from the open book", Toast.LENGTH_LONG)
          .show();
      return;
    }
    if (destination == null) {
      file.delete();
      return;
    }
    new Thread(
            () -> {
              try (OutputStream out =
                  activity.getContentResolver().openOutputStream(destination, "wt")) {
                if (out == null) throw new IOException("Destination is unavailable");
                Files.copy(file.toPath(), out);
              } catch (IOException | SecurityException e) {
                activity.runOnUiThread(
                    () ->
                        Toast.makeText(
                                activity,
                                "Could not save file: " + e.getMessage(),
                                Toast.LENGTH_LONG)
                            .show());
              } finally {
                file.delete();
              }
            },
            "file export")
        .start();
  }
}
