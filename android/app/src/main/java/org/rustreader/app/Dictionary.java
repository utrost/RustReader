package org.rustreader.app;

import android.app.*;
import android.content.*;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.widget.*;
import java.util.concurrent.atomic.AtomicInteger;

/** Keeps the book, its zoom and the invoking selection in place during lookup. */
final class Dictionary {
  static final int PICK = 8724;

  interface Host {
    Dictionary dictionary();
  }

  private final Activity activity;
  private final SharedPreferences prefs;
  private final AtomicInteger revision = new AtomicInteger();
  private String word, language;

  Dictionary(Activity a) {
    activity = a;
    prefs = a.getSharedPreferences("dictionaries", 0);
  }

  static void show(Activity a, String word) {
    ((Host) a).dictionary().show(word);
  }

  private void show(String selected) {
    word = selected;
    language = prefs.getString("language", "en");
    int version = revision.incrementAndGet();
    LinearLayout form = new LinearLayout(activity);
    form.setOrientation(LinearLayout.VERTICAL);
    RadioGroup langs = new RadioGroup(activity);
    langs.setOrientation(LinearLayout.HORIZONTAL);
    form.addView(langs);
    for (String lang : new String[] {"en", "de"}) {
      RadioButton b = new RadioButton(activity);
      b.setText(lang.equals("de") ? "Deutsch" : "English");
      langs.addView(b);
      b.setChecked(lang.equals(language));
    }
    Intent lookupIntent =
        new Intent(Intent.ACTION_PROCESS_TEXT)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_PROCESS_TEXT, selected)
            .putExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, true);
    if (!activity.getPackageManager().queryIntentActivities(lookupIntent, 0).isEmpty()) {
      Button installed = new Button(activity);
      installed.setText("Open dictionary app…");
      installed.setOnClickListener(
          v ->
              activity.startActivity(
                  Intent.createChooser(lookupIntent, "Choose a dictionary app")));
      form.addView(installed);
    }
    TextView text = new TextView(activity);
    text.setTextIsSelectable(true);
    int pad = (int) (16 * activity.getResources().getDisplayMetrics().density);
    text.setPadding(pad, pad, pad, pad);
    ScrollView scroll = new ScrollView(activity);
    scroll.addView(text);
    form.addView(scroll);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle(selected)
            .setView(form)
            .setPositiveButton("Close", null)
            .setNeutralButton(
                "Choose dictionary…",
                (d, w) ->
                    activity.startActivityForResult(
                        new Intent(Intent.ACTION_OPEN_DOCUMENT)
                            .addCategory(Intent.CATEGORY_OPENABLE)
                            .setType("*/*")
                            .addFlags(
                                Intent.FLAG_GRANT_READ_URI_PERMISSION
                                    | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),
                        PICK))
            .create();
    Runnable lookup =
        () -> {
          String uri = prefs.getString(language, "");
          String requested = language;
          if (uri.isEmpty()) {
            text.setText(
                "Choose a local StarDict ZIP or a UTF-8 word–definition file with tab-separated"
                    + " columns.");
            return;
          }
          text.setText("Looking up…");
          new Thread(
                  () -> {
                    String result;
                    try (ParcelFileDescriptor fd =
                        activity.getContentResolver().openFileDescriptor(Uri.parse(uri), "r")) {
                      if (fd == null) throw new java.io.IOException("Cannot open dictionary");
                      result = Native.define(fd.getFd(), selected);
                    } catch (Exception e) {
                      result = e.getMessage();
                    }
                    String definition = result;
                    activity.runOnUiThread(
                        () -> {
                          if (version == revision.get()
                              && requested.equals(language)
                              && dialog.isShowing()) text.setText(definition);
                        });
                  },
                  "Offline dictionary")
              .start();
        };
    for (int i = 0; i < langs.getChildCount(); i++) {
      final String lang = i == 0 ? "en" : "de";
      langs
          .getChildAt(i)
          .setOnClickListener(
              v -> {
                language = lang;
                prefs.edit().putString("language", lang).apply();
                lookup.run();
              });
    }
    dialog.show();
    lookup.run();
  }

  void picked(Intent data) {
    if (data == null || data.getData() == null || word == null) return;
    try {
      Uri uri = data.getData();
      activity
          .getContentResolver()
          .takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
      prefs.edit().putString(language, uri.toString()).apply();
      show(word);
    } catch (Exception e) {
      Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
    }
  }
}
