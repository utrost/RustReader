package org.rustreader.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.function.Consumer;

// Hold the export outside the Activity bundle while the system file picker is open.
final class FileExport {
  static final int REQUEST = 42;
  private final Activity activity;
  private File pending;
  private Uri editedSource;
  private Consumer<Boolean> completion;
  private boolean preparing;
  private volatile RangeProgress rangeProgress;
  private static final java.util.concurrent.Executor RANGE_WORKER =
      work -> new Thread(work, "range extraction").start();

  void cancelRange() {
    if (rangeProgress != null) rangeProgress.cancel();
  }

  private boolean finishRange(RangeProgress progress) {
    if (rangeProgress == progress) rangeProgress = null;
    return progress.finish();
  }

  FileExport(Activity activity, Bundle state) {
    this.activity = activity;
    String name = state == null ? null : state.getString("notesExport");
    if (name != null
        && name.equals(new File(name).getName())
        && (name.startsWith("notes-") && name.endsWith(".md")
            || name.startsWith("extract-") && name.endsWith(".tmp"))) {
      pending = new File(activity.getCacheDir(), name);
      String protectedUri = state.getString("editedSource");
      if (protectedUri != null) editedSource = Uri.parse(protectedUri);
    }
  }

  void save(Bundle state) {
    if (pending != null) {
      state.putString("notesExport", pending.getName());
      if (editedSource != null) state.putString("editedSource", editedSource.toString());
    }
  }

  void start(String filename, String markdown) {
    if (preparing || pending != null || rangeProgress != null) return;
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
    extract(
        worker,
        name(filename, "metadata"),
        target -> {
          try (android.os.ParcelFileDescriptor fd = DocumentAccess.open(activity, uri, false)) {
            File library = new File(activity.getApplicationInfo().nativeLibraryDir, "libpdfium.so");
            Native.writeMetadata(
                fd.getFd(), pdf, filename, library.getAbsolutePath(), target.getAbsolutePath());
            return "json";
          }
        });
  }

  String rangeAction(boolean pdf) {
    return rangeProgress == null
        ? "Select or export " + (pdf ? "pages…" : "chapters…")
        : "Text preparation progress…";
  }

  void range(
      String filename, long book, boolean pdf, int current, int count, ReadingWindow window) {
    if (rangeProgress != null) {
      rangeProgress.show();
      return;
    }
    if (preparing || pending != null) {
      Toast.makeText(activity, "Another export is in progress.", Toast.LENGTH_SHORT).show();
      return;
    }
    String units = pdf ? "pages" : "chapters";
    SectionRange range =
        new SectionRange(activity, current + 1, Math.min(current + 2, count), count);
    android.widget.TextView limits = new android.widget.TextView(activity);
    limits.setText("Choose from 1 through " + count + ".");
    range.addView(limits, 0);
    android.app.AlertDialog dialog =
        new android.app.AlertDialog.Builder(activity)
            .setTitle("Select or export " + units)
            .setView(range.scrollable())
            .setNegativeButton("Cancel", null)
            .setNeutralButton("Select passage…", null)
            .setPositiveButton("Save text…", null)
            .create();
    dialog.setOnShowListener(
        d -> {
          dialog
              .getButton(android.app.AlertDialog.BUTTON_POSITIVE)
              .setOnClickListener(
                  v -> {
                    int[] bounds = range.read();
                    if (bounds == null) return;
                    int a = bounds[0], b = bounds[1];
                    dialog.dismiss();
                    RangeProgress progress = new RangeProgress(activity, pdf, a, b);
                    rangeProgress = progress;
                    extract(
                        RANGE_WORKER,
                        name(filename, units + " " + a + "-" + b),
                        file -> {
                          Native.extractRange(book, pdf, a, b, file.getAbsolutePath(), progress);
                          return "txt";
                        },
                        progress);
                  });
          dialog
              .getButton(android.app.AlertDialog.BUTTON_NEUTRAL)
              .setOnClickListener(
                  v -> {
                    int[] bounds = range.read();
                    if (bounds == null) return;
                    dialog.dismiss();
                    selectPassage(book, pdf, bounds, filename, window);
                  });
        });
    dialog.show();
    ReadingWindow.fitInputDialog(activity, dialog);
  }

  private void selectPassage(
      long book, boolean pdf, int[] bounds, String filename, ReadingWindow window) {
    boolean source = window.copyWithSource();
    RangeProgress progress = new RangeProgress(activity, pdf, bounds[0], bounds[1]);
    rangeProgress = progress;
    RANGE_WORKER.execute(
        () -> {
          try {
            org.json.JSONArray result =
                new org.json.JSONArray(
                    Native.readPassage(
                        book, pdf, bounds[0], bounds[1], filename, source, progress));
            String text = result.getString(0), bibliography = result.getString(1);
            org.json.JSONArray anchors = result.getJSONArray(2), skipped = result.getJSONArray(3);
            java.util.ArrayList<String> missing = new java.util.ArrayList<>();
            for (int i = 0; i < skipped.length(); i++) missing.add(skipped.getString(i));
            String notice =
                missing.isEmpty()
                    ? null
                    : "Sections without selectable text: " + String.join(", ", missing);
            activity.runOnUiThread(
                () -> {
                  if (!finishRange(progress)) return;
                  new PageActions(activity)
                      .select(
                          text,
                          (action, start, end, quote) -> {
                            String ref = null;
                            if (source) {
                              while (start < end && Character.isWhitespace(text.charAt(start)))
                                start++;
                              while (end > start && Character.isWhitespace(text.charAt(end - 1)))
                                end--;
                              String a = location(anchors, start), b = location(anchors, end - 1);
                              ref = bibliography + " · " + a + (a.equals(b) ? "" : " – " + b);
                            }
                            window.copyPassage(quote).accept(ref);
                          },
                          false,
                          null,
                          notice);
                });
          } catch (IOException | org.json.JSONException e) {
            activity.runOnUiThread(
                () -> {
                  if (finishRange(progress))
                    Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                });
          }
        });
  }

  private static String location(org.json.JSONArray anchors, int position) {
    int lo = 0, hi = anchors.length();
    while (lo < hi) {
      int mid = (lo + hi) >>> 1;
      if (anchors.optJSONArray(mid).optInt(0) <= position) lo = mid + 1;
      else hi = mid;
    }
    return anchors.optJSONArray(Math.max(0, lo - 1)).optString(1);
  }

  interface Source {
    String write(File destination) throws IOException;
  }

  void extract(java.util.concurrent.Executor worker, String basename, Source source) {
    extract(worker, basename, source, null);
  }

  void editedCopy(
      java.util.concurrent.Executor worker,
      String basename,
      Uri original,
      Source source,
      Consumer<Boolean> done) {
    if (preparing || pending != null || rangeProgress != null) {
      Toast.makeText(activity, "Another export is in progress.", Toast.LENGTH_SHORT).show();
      done.accept(false);
      return;
    }
    editedSource = original;
    completion = done;
    extract(worker, basename, source);
  }

  private void complete(boolean saved) {
    preparing = false;
    editedSource = null;
    Consumer<Boolean> notify = completion;
    completion = null;
    if (notify != null && !activity.isDestroyed() && !activity.isFinishing()) notify.accept(saved);
  }

  private void extract(
      java.util.concurrent.Executor worker,
      String basename,
      Source source,
      RangeProgress progress) {
    if (preparing || pending != null || rangeProgress != progress) return;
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
                  if ((progress != null && !finishRange(progress))
                      || activity.isDestroyed()
                      || activity.isFinishing()) {
                    ready.delete();
                    complete(false);
                    return;
                  }
                  pending = ready;
                  try {
                    choose(basename + "." + ext, mime == null ? "application/octet-stream" : mime);
                  } catch (android.content.ActivityNotFoundException | SecurityException e) {
                    ready.delete();
                    pending = null;
                    complete(false);
                    Toast.makeText(activity, "No file picker available", Toast.LENGTH_LONG).show();
                  }
                });
          } catch (IOException | SecurityException e) {
            if (file != null) file.delete();
            activity.runOnUiThread(
                () -> {
                  complete(false);
                  if ((progress == null || finishRange(progress)) && !activity.isDestroyed())
                    Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                });
          }
        });
  }

  void finish(Uri destination, Uri openBook) {
    Uri source = editedSource == null ? openBook : editedSource;
    File file = pending;
    pending = null;
    if (file == null) return;
    if (source != null && source.equals(destination)) {
      file.delete();
      complete(false);
      Toast.makeText(activity, "Choose a different file from the open book", Toast.LENGTH_LONG)
          .show();
      return;
    }
    if (destination == null) {
      file.delete();
      complete(false);
      return;
    }
    preparing = true;
    new Thread(
            () -> {
              try {
                if (source != null && DocumentAccess.sameFile(activity, source, destination)) {
                  throw new IOException("Choose a different file from the open book");
                }
                try (OutputStream out =
                    activity.getContentResolver().openOutputStream(destination, "wt")) {
                  if (out == null) throw new IOException("Destination is unavailable");
                  Files.copy(file.toPath(), out);
                }
                activity.runOnUiThread(() -> complete(true));
              } catch (IOException | SecurityException e) {
                activity.runOnUiThread(
                    () -> {
                      complete(false);
                      Toast.makeText(
                              activity, "Could not save file: " + e.getMessage(), Toast.LENGTH_LONG)
                          .show();
                    });
              } finally {
                file.delete();
              }
            },
            "file export")
        .start();
  }
}
