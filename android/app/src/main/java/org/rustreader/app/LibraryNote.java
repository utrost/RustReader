package org.rustreader.app;

import android.app.AlertDialog;
import android.app.ProgressDialog;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.concurrent.Callable;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;

/** Review one selected passage and retain the same confirmation on retry. */
final class LibraryNote {
  private final LibraryPlace book;
  private final CloudBrowser cloud;
  private final String text;
  private JSONObject edition, passage;

  LibraryNote(LibraryPlace book, CloudBrowser cloud, String text) {
    this.book = book;
    this.cloud = cloud;
    this.text = text;
  }

  private void request(
      Callable<JSONObject> operation, Consumer<JSONObject> success, Runnable retry) {
    ProgressDialog progress = new ProgressDialog(book.activity);
    progress.setMessage("Contacting Library…");
    progress.setCancelable(false);
    progress.show();
    book.worker.execute(
        () -> {
          try {
            JSONObject reply = operation.call();
            book.activity.runOnUiThread(
                () -> {
                  if (!book.activity.isDestroyed()) progress.dismiss();
                  if (book.reader.active()) success.accept(reply);
                });
          } catch (Exception e) {
            book.activity.runOnUiThread(
                () -> {
                  if (!book.activity.isDestroyed()) progress.dismiss();
                  if (!book.reader.active()) return;
                  AlertDialog.Builder error =
                      new AlertDialog.Builder(book.activity)
                          .setMessage(
                              e.getMessage() == null
                                  ? "The Library request was interrupted."
                                  : e.getMessage())
                          .setNegativeButton("Cancel", null);
                  if (retry != null) error.setPositiveButton("Retry", (d, w) -> retry.run());
                  error.show();
                });
          }
        });
  }

  private JSONObject send(String body) throws Exception {
    return new JSONObject(
        cloud.notes(edition.getString("file"), edition.getString("revision"), body));
  }

  void choose() {
    request(
        () -> {
          if (text.trim().isEmpty() || text.getBytes(StandardCharsets.UTF_8).length > 24000)
            throw new IOException("Select a quotation of up to 24,000 UTF-8 bytes.");
          String paired =
              book.activity.getSharedPreferences("library-place-v1", 0).getString(book.key, null);
          if (paired == null)
            throw new IOException("First import a reading place from this book in Library.");
          edition = new JSONObject(paired);
          book.verify(edition);
          passage =
              new JSONObject()
                  .put("protocol", "library-passage")
                  .put("version", 1)
                  .put("edition", edition)
                  .put("point", book.reader.current());
          JSONObject reply = send("");
          reply.getJSONArray("notes");
          return reply;
        },
        reply -> {
          ArrayList<String> names = new ArrayList<>();
          ArrayList<Long> ids = new ArrayList<>();
          JSONArray list = reply.optJSONArray("notes");
          for (int i = 0; i < list.length(); i++) {
            JSONObject note = list.optJSONObject(i);
            if (note != null && note.optBoolean("available") && !note.isNull("name")) {
              names.add(note.optString("name"));
              ids.add(note.optLong("id"));
            }
          }
          AlertDialog.Builder dialog =
              new AlertDialog.Builder(book.activity)
                  .setTitle("Send to Library note")
                  .setNegativeButton("Cancel", null);
          if (names.isEmpty())
            dialog.setMessage("Attach a Markdown or text note to this book in Library first.");
          else dialog.setItems(names.toArray(new String[0]), (d, i) -> preview(ids.get(i)));
          dialog.show();
        },
        null);
  }

  private String body(long id, String digest) throws Exception {
    return new JSONObject()
        .put("noteId", id)
        .put("passage", passage)
        .put("text", text)
        .put("digest", digest)
        .toString();
  }

  private void preview(long id) {
    request(
        () -> {
          JSONObject p = send(body(id, ""));
          if (p.getString("digest").isEmpty() || p.getString("url").isEmpty())
            throw new IOException("Invalid quotation preview.");
          p.getString("citation");
          p.getString("name");
          return p;
        },
        p -> {
          ScrollView scroll = new ScrollView(book.activity);
          TextView content = new TextView(book.activity);
          int pad = (int) (20 * book.activity.getResources().getDisplayMetrics().density);
          content.setPadding(pad, pad, pad, pad);
          content.setText(
              "Anyone with access to this note can read the addition.\n\n"
                  + text
                  + "\n\n"
                  + p.optString("citation")
                  + "\n"
                  + p.optString("url"));
          scroll.addView(content);
          new AlertDialog.Builder(book.activity)
              .setTitle("Append to " + p.optString("name") + "?")
              .setView(scroll)
              .setNegativeButton("Cancel", null)
              .setPositiveButton("Append", (d, w) -> append(id, p.optString("digest")))
              .show();
        },
        () -> preview(id));
  }

  private void append(long id, String digest) {
    request(
        () -> {
          JSONObject reply = send(body(id, digest));
          if (!reply.optBoolean("appended"))
            throw new IOException("Library did not confirm the append.");
          return reply;
        },
        reply ->
            android.widget.Toast.makeText(
                    book.activity,
                    "Quotation appended to the linked note.",
                    android.widget.Toast.LENGTH_LONG)
                .show(),
        () -> append(id, digest));
  }
}
