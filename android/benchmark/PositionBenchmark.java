package org.rustreader.app;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Context;
import android.content.SharedPreferences;
import android.os.Bundle;
import java.util.Arrays;

// Uses dedicated test records. Measure a durable update as the number of
// previously opened documents grows, and verify migration of existing places.
public final class PositionBenchmark extends Instrumentation {
  private static final String SCALE = "rustreader-benchmark-position-scale";
  private static final String EPUB = "__rustreader_benchmark_epub__",
      PDF = "__rustreader_benchmark_pdf__";

  @Override
  public void onCreate(Bundle args) {
    super.onCreate(args);
    start();
  }

  @Override
  public void onStart() {
    Bundle report = new Bundle();
    Context context = getTargetContext();
    SharedPreferences legacy = context.getSharedPreferences("reader", Context.MODE_PRIVATE);
    try {
      clear(context, legacy);
      if (!legacy
          .edit()
          .putString(EPUB + "#spine", "Text/Winter.xhtml")
          .putInt(EPUB + "#offset", 678)
          .putInt(EPUB + "#figure", 3)
          .putInt(EPUB + "#font", 28)
          .putInt(PDF + "#page", 19)
          .putBoolean(PDF + "#spread", true)
          .putBoolean(PDF + "#fitPage", true)
          .putFloat(PDF + "#zoom", 2.5f)
          .putFloat(PDF + "#x", 0.4f)
          .putFloat(PDF + "#y", 0.6f)
          .commit()) throw new AssertionError("Could not stage legacy reading positions");
      SharedPreferences epub = Positions.book(context, EPUB);
      SharedPreferences pdf = Positions.book(context, PDF);
      if (!epub.getString("spine", "").equals("Text/Winter.xhtml")
          || epub.getInt("offset", 0) != 678
          || epub.getInt("figure", -1) != 3
          || epub.getInt("font", 0) != 28
          || pdf.getInt("page", 0) != 19
          || !pdf.getBoolean("spread", false)
          || !pdf.getBoolean("fitPage", false)
          || pdf.getFloat("zoom", 0) != 2.5f
          || pdf.getFloat("x", 0) != 0.4f
          || pdf.getFloat("y", 0) != 0.6f)
        throw new AssertionError("Legacy position changed during migration");
      if (!pdf.edit().putInt("page", 21).commit()
          || Positions.book(context, PDF).getInt("page", 0) != 21)
        throw new AssertionError("An older position overwrote the new position");
      SharedPreferences scale = context.getSharedPreferences(SCALE, Context.MODE_PRIVATE);
      SharedPreferences.Editor seed = scale.edit();
      for (int i = 0; i < 20000; i++) {
        String key = "content://example.org/books/" + i + "#";
        seed.putInt(key + "page", i % 200)
            .putBoolean(key + "spread", true)
            .putFloat(key + "zoom", 1.5f);
      }
      if (!seed.commit()) throw new AssertionError("Could not stage benchmark records");
      report.putString("combined_milliseconds", writes(scale));
      report.putString("single_milliseconds", writes(pdf));
      report.putInt("documents", 20000);
      report.putString("migration", "EPUB and PDF positions preserved");
      clear(context, legacy);
      finish(Activity.RESULT_OK, report);
    } catch (Throwable e) {
      clear(context, legacy);
      report.putString("error", android.util.Log.getStackTraceString(e));
      finish(Activity.RESULT_CANCELED, report);
    }
  }

  private static String writes(SharedPreferences prefs) {
    double[] timings = new double[7];
    for (int i = 0; i < timings.length; i++) {
      long start = System.nanoTime();
      if (!prefs.edit().putInt("page", 100 + i).commit())
        throw new AssertionError("Could not save reading position");
      timings[i] = (System.nanoTime() - start) / 1e6;
    }
    return Arrays.toString(timings);
  }

  private static void clear(Context c, SharedPreferences old) {
    for (String id : new String[] {EPUB, PDF}) {
      SharedPreferences.Editor edit = old.edit();
      for (String key :
          new String[] {
            "spine", "offset", "figure", "font", "page", "spread", "fitPage", "zoom", "x", "y"
          }) edit.remove(id + "#" + key);
      edit.commit();
      c.deleteSharedPreferences("position-" + Positions.hash(id));
    }
    c.deleteSharedPreferences(SCALE);
  }
}
