package org.rustreader.app;

import android.app.AlertDialog;
import android.os.ParcelFileDescriptor;
import android.widget.*;
import java.io.Closeable;
import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.concurrent.*;
import java.util.regex.*;
import org.json.*;

// Text and outline access stays off the rendering worker. The secondary PDF
// session opens on the first request and owns its descriptor until close.
final class PdfTools implements Closeable {
  private final FixedActivity activity;
  private final ParcelFileDescriptor fd;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private long handle;
  private volatile int generation;

  PdfTools(FixedActivity activity, ParcelFileDescriptor fd) {
    this.activity = activity;
    this.fd = fd;
  }

  private long document() throws IOException {
    if (handle == 0) {
      File library = new File(activity.getApplicationInfo().nativeLibraryDir, "libpdfium.so");
      handle = Native.openPdf(fd.getFd(), library.getAbsolutePath());
    }
    return handle;
  }

  private void post(int token, Runnable result) {
    activity.runOnUiThread(
        () -> {
          if (token == generation && !activity.isFinishing() && !activity.isDestroyed())
            result.run();
        });
  }

  void inspect(boolean contents, String file) {
    int token = ++generation;
    worker.execute(
        () -> {
          try {
            JSONArray fields = new JSONArray(Native.pdfInfo(document(), contents));
            post(
                token,
                () -> {
                  AlertDialog.Builder dialog = new AlertDialog.Builder(activity);
                  if (contents) {
                    dialog.setTitle("Contents");
                    String[] titles = new String[fields.length()];
                    for (int i = 0; i < titles.length; i++)
                      titles[i] = fields.optJSONArray(i).optString(1);
                    if (titles.length == 0) dialog.setMessage("This PDF has no bookmarks.");
                    else
                      dialog.setItems(
                          titles,
                          (d, i) -> activity.goToPage(fields.optJSONArray(i).optInt(0) + 1));
                  } else {
                    StringBuilder details = new StringBuilder(file);
                    for (int i = 0; i < fields.length(); i++) {
                      JSONArray field = fields.optJSONArray(i);
                      details
                          .append("\n\n")
                          .append(field.optString(0))
                          .append("\n")
                          .append(field.optString(1));
                    }
                    dialog.setTitle("Book details").setMessage(details);
                  }
                  dialog.setNegativeButton("Close", null).show();
                });
          } catch (Exception e) {
            post(token, () -> message(e));
          }
        });
  }

  void find(int count) {
    EditText term = new EditText(activity);
    term.setSingleLine(true);
    new AlertDialog.Builder(activity)
        .setTitle("Find in PDF")
        .setView(term)
        .setPositiveButton("Search", (d, w) -> results(term.getText().toString().trim(), count))
        .setNegativeButton("Cancel", null)
        .show();
  }

  private void results(String term, int count) {
    if (term.isEmpty()) return;
    int token = ++generation;
    Pattern pattern =
        Pattern.compile(Pattern.quote(term), Pattern.CASE_INSENSITIVE | Pattern.UNICODE_CASE);
    ArrayList<Integer> pages = new ArrayList<>();
    ArrayAdapter<String> rows = new ArrayAdapter<>(activity, android.R.layout.simple_list_item_1);
    ListView list = new ListView(activity);
    list.setAdapter(rows);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Searching…")
            .setView(list)
            .setNegativeButton("Close", null)
            .create();
    dialog.setOnDismissListener(
        d -> {
          if (token == generation) ++generation;
        });
    list.setOnItemClickListener(
        (parent, view, index, id) -> {
          activity.goToPage(pages.get(index) + 1);
          dialog.dismiss();
        });
    dialog.show();
    worker.execute(
        () -> {
          int found = 0;
          try {
            long doc = document();
            for (int p = 0; p < count && token == generation && found < 200; p++) {
              String text = Native.pdfText(doc, p);
              Matcher match = pattern.matcher(text);
              ArrayList<String> batch = new ArrayList<>();
              while (found < 200 && match.find()) {
                int end = Math.min(text.length(), match.end() + 55);
                batch.add(
                    "Page "
                        + (p + 1)
                        + " · "
                        + text.substring(match.start(), end).replaceAll("\\s+", " "));
                found++;
              }
              final int page = p;
              if (!batch.isEmpty())
                post(
                    token,
                    () -> {
                      for (String line : batch) {
                        pages.add(page);
                        rows.add(line);
                      }
                    });
            }
            final int total = found;
            post(
                token,
                () ->
                    dialog.setTitle(
                        total == 0
                            ? "No matches"
                            : total == 200 ? "First 200 matches" : total + " matches"));
          } catch (Exception e) {
            post(
                token,
                () -> {
                  dialog.dismiss();
                  message(e);
                });
          }
        });
  }

  private void message(Exception e) {
    new AlertDialog.Builder(activity)
        .setTitle("PDF information unavailable")
        .setMessage(e.getMessage())
        .setPositiveButton("Close", null)
        .show();
  }

  @Override
  public void close() {
    ++generation;
    worker.execute(
        () -> {
          if (handle != 0) Native.close(handle);
          try {
            fd.close();
          } catch (IOException ignored) {
          }
        });
    worker.shutdown();
  }
}
