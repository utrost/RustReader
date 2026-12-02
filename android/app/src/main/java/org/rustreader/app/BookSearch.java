package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.widget.ArrayAdapter;
import android.widget.EditText;
import android.widget.ListView;
import java.io.IOException;
import java.util.ArrayList;
import java.util.concurrent.Executor;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.BooleanSupplier;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

// Read one page or chapter at a time on the document's worker. A result can be
// opened as soon as it arrives, even if the remaining text takes minutes to scan.
final class BookSearch {
  interface Text {
    String read(int section) throws IOException;
  }

  interface Selection {
    void open(int section, int start, int end, String term, int occurrence);
  }

  private static final int LIMIT = 200;

  static void prompt(
      Activity activity,
      Executor worker,
      String title,
      String unit,
      int count,
      BooleanSupplier current,
      Text source,
      Selection selection) {
    EditText term = new EditText(activity);
    term.setSingleLine(true);
    new AlertDialog.Builder(activity)
        .setTitle(title)
        .setView(term)
        .setPositiveButton(
            "Search",
            (d, w) -> {
              String query = term.getText().toString().trim();
              if (!query.isEmpty() && current.getAsBoolean())
                results(activity, worker, query, unit, count, current, source, selection);
            })
        .setNegativeButton("Cancel", null)
        .show();
  }

  private static void results(
      Activity activity,
      Executor worker,
      String query,
      String unit,
      int count,
      BooleanSupplier current,
      Text source,
      Selection selection) {
    Pattern pattern =
        Pattern.compile(Pattern.quote(query), Pattern.CASE_INSENSITIVE | Pattern.UNICODE_CASE);
    AtomicBoolean closed = new AtomicBoolean();
    BooleanSupplier active = () -> !closed.get() && current.getAsBoolean();
    ArrayList<int[]> locations = new ArrayList<>();
    ArrayAdapter<String> rows = new ArrayAdapter<>(activity, android.R.layout.simple_list_item_1);
    ListView list = new ListView(activity);
    list.setAdapter(rows);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Searching…")
            .setView(list)
            .setNegativeButton("Close", null)
            .create();
    dialog.setOnDismissListener(d -> closed.set(true));
    list.setOnItemClickListener(
        (parent, view, index, id) -> {
          int[] hit = locations.get(index);
          dialog.dismiss();
          if (current.getAsBoolean()) selection.open(hit[0], hit[1], hit[2], query, hit[3]);
        });
    dialog.show();
    worker.execute(
        () -> {
          int found = 0, skipped = 0;
          for (int section = 0;
              section < count && found < LIMIT && active.getAsBoolean();
              section++) {
            String text;
            try {
              text = source.read(section);
            } catch (IOException e) {
              skipped++;
              continue;
            }
            Matcher match = pattern.matcher(text);
            ArrayList<String> batch = new ArrayList<>();
            ArrayList<int[]> targets = new ArrayList<>();
            int occurrence = 0;
            while (found < LIMIT && match.find()) {
              int end = Math.min(text.length(), match.end() + 55);
              if (end < text.length() && Character.isLowSurrogate(text.charAt(end))) end++;
              batch.add(
                  unit
                      + " "
                      + (section + 1)
                      + " · "
                      + text.substring(match.start(), end).replaceAll("\\s+", " "));
              targets.add(new int[] {section, match.start(), match.end(), occurrence++});
              found++;
            }
            if (!batch.isEmpty())
              activity.runOnUiThread(
                  () -> {
                    if (!active.getAsBoolean()) return;
                    locations.addAll(targets);
                    rows.addAll(batch);
                  });
          }
          String result =
              found == 0
                  ? "No matches"
                  : found == LIMIT
                      ? "First " + LIMIT + " matches"
                      : found + (found == 1 ? " match" : " matches");
          String summary = skipped == 0 ? result : result + " · " + skipped + " unreadable";
          activity.runOnUiThread(
              () -> {
                if (active.getAsBoolean()) dialog.setTitle(summary);
              });
        });
  }

  private BookSearch() {}
}
