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

  private static final int BATCH_SIZE = 200;
  private static final Pattern WHITESPACE = Pattern.compile("\\s+");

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
            .setPositiveButton("More results", null)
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
    android.widget.Button more = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
    more.setVisibility(android.view.View.GONE);
    class Scan implements Runnable {
      int section, found, skipped, occurrence;
      String text;
      Matcher matches;

      @Override
      public void run() {
        int begin = found;
        while (active.getAsBoolean() && section < count && found - begin < BATCH_SIZE) {
          if (matches == null) {
            try {
              text = source.read(section);
            } catch (IOException e) {
              skipped++;
              section++;
              continue;
            }
            matches = pattern.matcher(text);
            occurrence = 0;
          }
          ArrayList<String> batch = new ArrayList<>();
          ArrayList<int[]> targets = new ArrayList<>();
          while (found - begin < BATCH_SIZE && matches.find()) {
            int end = Math.min(text.length(), matches.end() + 55);
            if (end < text.length() && Character.isLowSurrogate(text.charAt(end))) end++;
            String snippet =
                WHITESPACE.matcher(text.substring(matches.start(), end)).replaceAll(" ");
            batch.add(unit + " " + (section + 1) + " · " + snippet);
            targets.add(new int[] {section, matches.start(), matches.end(), occurrence++});
            found++;
          }
          if (!batch.isEmpty())
            activity.runOnUiThread(
                () -> {
                  if (!active.getAsBoolean()) return;
                  boolean firstNew = begin > 0 && locations.size() == begin;
                  locations.addAll(targets);
                  rows.addAll(batch);
                  if (firstNew) list.setSelection(begin);
                });
          if (found - begin < BATCH_SIZE) {
            section++;
            matches = null;
            text = null;
          }
        }
        boolean paused = section < count;
        String result = found == 0 ? "No matches" : found + (found == 1 ? " match" : " matches");
        if (paused) result += " so far";
        String summary = skipped == 0 ? result : result + " · " + skipped + " unreadable";
        activity.runOnUiThread(
            () -> {
              if (!active.getAsBoolean()) return;
              dialog.setTitle(summary);
              more.setVisibility(paused ? android.view.View.VISIBLE : android.view.View.GONE);
            });
      }
    }
    Scan scan = new Scan();
    more.setOnClickListener(
        v -> {
          more.setVisibility(android.view.View.GONE);
          dialog.setTitle("Searching…");
          worker.execute(scan);
        });
    worker.execute(scan);
  }

  private BookSearch() {}
}
