package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.view.View;
import android.widget.Button;
import android.widget.Toast;
import java.io.IOException;
import java.util.concurrent.Executor;
import java.util.function.BooleanSupplier;
import org.json.*;

/** An explicitly started passage can span reflowed pages, text blocks and spine items. */
final class EpubSelection {
  private final Activity activity;
  private final Button cancel;
  private int[] anchor;
  private int revision;

  EpubSelection(Activity activity, Button cancel) {
    this.activity = activity;
    this.cancel = cancel;
    cancel.setVisibility(View.GONE);
    cancel.setOnClickListener(v -> clear());
  }

  String action() {
    return anchor == null ? "Extend selection" : "Finish selection";
  }

  boolean active() {
    return cancel.getVisibility() == View.VISIBLE;
  }

  void clear() {
    revision++;
    anchor = null;
    cancel.setVisibility(View.GONE);
  }

  void select(
      int chapter,
      int start,
      int end,
      Executor worker,
      long book,
      String name,
      Bookmarks marks,
      ReadingWindow window,
      BooleanSupplier current) {
    if (anchor == null) {
      anchor = new int[] {chapter, start, end};
      cancel.setText("Started in chapter " + (chapter + 1) + " · Cancel selection");
      cancel.setVisibility(View.VISIBLE);
      cancel.announceForAccessibility(
          "Turn to the other end of the passage and select its last word.");
      Toast.makeText(
              activity,
              "Select a word at the other end, then choose Finish selection.",
              Toast.LENGTH_LONG)
          .show();
      return;
    }
    int token = ++revision;
    int[] begin = anchor;
    cancel.setText("Preparing passage… · Cancel");
    worker.execute(
        () -> {
          try {
            JSONArray data =
                new JSONArray(
                    Native.epubQuotation(
                        book, begin[0], begin[1], begin[2], chapter, start, end, name));
            JSONObject passage = data.getJSONObject(0);
            String quote = passage.getString("text"), location = passage.getString("location");
            String source = data.getString(1) + " · " + location;
            JSONArray pieces = passage.getJSONArray("fragments"),
                skipped = passage.getJSONArray("skipped");
            JSONObject first = pieces.getJSONObject(0);
            JSONArray place =
                new JSONArray()
                    .put(first.getString("spine"))
                    .put(first.getInt("offset"))
                    .put(-1)
                    .put(location)
                    .put(pieces);
            StringBuilder preview = new StringBuilder(location);
            if (skipped.length() > 0) {
              preview.append("\n\nSections without selectable text: ");
              for (int i = 0; i < skipped.length(); i++) {
                if (i > 0) preview.append(", ");
                preview.append(skipped.getString(i));
              }
            }
            preview.append("\n\n");
            if (quote.length() <= 4000) preview.append(quote);
            else {
              int left = Character.isHighSurrogate(quote.charAt(2999)) ? 2999 : 3000;
              int right = quote.length() - 800;
              if (Character.isLowSurrogate(quote.charAt(right))) right++;
              preview.append(quote, 0, left).append("\n[…]\n").append(quote.substring(right));
            }
            activity.runOnUiThread(
                () -> {
                  if (token != revision || !current.getAsBoolean()) return;
                  clear();
                  new AlertDialog.Builder(activity)
                      .setTitle("Selected passage")
                      .setMessage(preview)
                      .setPositiveButton(
                          "Copy",
                          (d, w) ->
                              window
                                  .copyPassage(quote)
                                  .accept(window.copyWithSource() ? source : null))
                      .setNegativeButton(
                          "Highlight", (d, w) -> marks.selection(place, quote, false))
                      .setNeutralButton("Add note", (d, w) -> marks.selection(place, quote, true))
                      .show();
                });
          } catch (IOException | JSONException e) {
            activity.runOnUiThread(
                () -> {
                  if (token != revision || !current.getAsBoolean()) return;
                  cancel.setText("Started in chapter " + (begin[0] + 1) + " · Cancel selection");
                  Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                });
          }
        });
  }
}
