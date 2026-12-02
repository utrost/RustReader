package org.rustreader.app;

import android.app.AlertDialog;
import android.os.ParcelFileDescriptor;
import java.io.Closeable;
import java.io.File;
import java.io.IOException;
import java.util.concurrent.*;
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
    int token = ++generation;
    BookSearch.prompt(
        activity,
        worker,
        "Find in PDF",
        "Page",
        count,
        () -> token == generation,
        page -> Native.pdfText(document(), page),
        (page, start, end, term, occurrence) -> {
          activity.goToPage(page + 1);
          worker.execute(
              () -> {
                try {
                  float[] bounds = Native.pdfMatch(document(), page, term, occurrence);
                  post(token, () -> activity.highlight(page, bounds));
                } catch (IOException ignored) {
                  // Extracted text may have no corresponding visible glyphs.
                }
              });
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
