package org.rustreader.app;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import java.io.File;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicReference;

// Time actual layout and decoded illustrations through the installed EPUB reader.
public final class EpubBenchmark extends Instrumentation {
  private Bundle arguments;
  private ReaderActivity activity;
  private ReadingPage surface;
  private TextView status;
  private Uri uri;
  private final StringBuilder rows = new StringBuilder();

  @Override
  public void onCreate(Bundle args) {
    super.onCreate(args);
    arguments = args;
    start();
  }

  @Override
  public void onStart() {
    Bundle result = new Bundle();
    try {
      if ("long-layout".equals(arguments.getString("mode"))) {
        java.util.concurrent.atomic.AtomicReference<Throwable> error =
            new java.util.concurrent.atomic.AtomicReference<>();
        runOnMainSync(
            () -> {
              try {
                LongChapter.check(getTargetContext());
              } catch (Throwable failed) {
                error.set(failed);
              }
            });
        if (error.get() != null) throw error.get();
        result.putString(
            "verified",
            "Every UTF-16 character and illustration across long-chapter boundaries, both"
                + " directions, reflow and resume");
        finish(Activity.RESULT_OK, result);
        return;
      }
      File dir = getTargetContext().getExternalFilesDir(null);
      SharedPreferences prefs = Positions.app(getTargetContext());
      String previous = prefs.getString("last", null);
      try {
        if ("endurance".equals(arguments.getString("mode"))) {
          int minutes = Integer.parseInt(arguments.getString("minutes", "30"));
          if (minutes < 1 || minutes > 480)
            throw new IllegalArgumentException("minutes must be 1–480");
          File[] files =
              dir.listFiles((parent, name) -> name.matches("benchmark(?:-[1-5])?\\.epub"));
          if (files == null || files.length == 0)
            throw new IllegalArgumentException("Stage benchmark EPUBs");
          java.util.Arrays.sort(files);
          long until = SystemClock.elapsedRealtime() + 60_000L * minutes;
          int rounds = 0;
          while (SystemClock.elapsedRealtime() < until) {
            File file = files[rounds % files.length];
            uri = Uri.fromFile(file);
            rows.setLength(0);
            reset();
            trial(++rounds);
            Bundle sample = new Bundle();
            sample.putString("document", file.getName());
            sample.putString("timings", rows.toString());
            sample.putLong("pss_kib", android.os.Debug.getPss());
            String[] fds = new File("/proc/self/fd").list();
            sample.putInt("fds", fds == null ? -1 : fds.length);
            sendStatus(1, sample);
            SystemClock.sleep(1200);
          }
          result.putInt("completed_rounds", rounds);
        } else {
          File file = new File(dir, "benchmark.epub");
          if (!file.isFile())
            throw new IllegalArgumentException("Stage benchmark.epub in the app's external files");
          uri = Uri.fromFile(file);
          if ("paging".equals(arguments.getString("mode"))) {
            reset();
            launch();
            try {
              String initial = awaitChange(null);
              runOnMainSync(() -> TabletBenchmark.wheel(surface, -1));
              String next = awaitChange(initial);
              runOnMainSync(() -> TabletBenchmark.wheel(surface, 1));
              if (!awaitChange(next).equals(initial))
                throw new AssertionError("Wheel did not return to passage");
              runOnMainSync(() -> surface.requestFocusFromTouch());
              sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_SPACE);
              if (!awaitChange(initial).equals(next))
                throw new AssertionError("Space did not advance to passage");
              result.putString("verified", "EPUB wheel forward, backward and Space");
            } finally {
              close();
            }
          } else {
            for (int trial = 1; trial <= 3; trial++) {
              reset();
              trial(trial);
            }
            result.putString("timings", rows.toString());
          }
        }
      } finally {
        if (previous == null) prefs.edit().remove("last").commit();
        else prefs.edit().putString("last", previous).commit();
      }
      finish(Activity.RESULT_OK, result);
    } catch (Throwable e) {
      result.putString("error", android.util.Log.getStackTraceString(e));
      finish(Activity.RESULT_CANCELED, result);
    }
  }

  private void reset() {
    SharedPreferences.Editor legacy = getTargetContext().getSharedPreferences("reader", 0).edit();
    SharedPreferences.Editor reset = Positions.book(getTargetContext(), uri.toString()).edit();
    for (String field :
        new String[] {
          "spine",
          "offset",
          "figure",
          "font",
          "textSize",
          "family",
          "leading",
          "margin",
          "theme",
          "readingStyleVersion"
        }) {
      legacy.remove(uri + "#" + field);
      reset.remove(field);
    }
    legacy.commit();
    reset.commit();
  }

  private void trial(int trial) {
    long start = System.nanoTime();
    launch();
    String location = awaitChange(null);
    record(trial, "open", start);
    start = System.nanoTime();
    for (int i = 1; i < 20; i++) {
      runOnMainSync(() -> activity.turn(true));
      location = awaitChange(location);
    }
    record(trial, "to20", start);
    String position = saved();
    start = System.nanoTime();
    runOnMainSync(() -> activity.setFontSize(28));
    awaitChange(null);
    record(trial, "reflow", start);
    if (!saved().equals(position)) throw new AssertionError("Reflow moved the reading anchor");
    close();
    start = System.nanoTime();
    launch();
    awaitChange(null);
    record(trial, "resume", start);
    if (!saved().equals(position)) throw new AssertionError("Resume moved the reading anchor");
    close();
  }

  private void launch() {
    activity =
        (ReaderActivity)
            startActivitySync(
                new Intent(getTargetContext(), ReaderActivity.class)
                    .setData(uri)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    surface = null;
    status = null;
    runOnMainSync(() -> scan(activity.getWindow().getDecorView()));
    if (surface == null || status == null) throw new AssertionError("Missing EPUB reading surface");
  }

  private void scan(View view) {
    if (view instanceof ReadingPage) surface = (ReadingPage) view;
    if (view.getClass() == TextView.class) status = (TextView) view;
    if (view instanceof ViewGroup) {
      ViewGroup group = (ViewGroup) view;
      for (int i = 0; i < group.getChildCount(); i++) scan(group.getChildAt(i));
    }
  }

  private String saved() {
    SharedPreferences p = Positions.book(getTargetContext(), uri.toString());
    return p.getString("spine", "?") + "/" + p.getInt("offset", -1) + "/" + p.getInt("figure", -2);
  }

  private String awaitChange(String previous) {
    long end = SystemClock.uptimeMillis() + 30000;
    AtomicReference<String> current = new AtomicReference<>();
    while (SystemClock.uptimeMillis() < end) {
      runOnMainSync(
          () -> {
            String progress = status.getText().toString();
            if (progress.startsWith("Chapter ") && surface.getContentDescription() != null) {
              current.set(progress + "/" + surface.anchor() + "/" + surface.figure());
            }
          });
      if (current.get() != null && !current.get().equals(previous)) return current.get();
      SystemClock.sleep(5);
    }
    throw new AssertionError("No readable page after " + previous);
  }

  private void close() {
    ReaderActivity closing = activity;
    runOnMainSync(closing::finish);
    long end = SystemClock.uptimeMillis() + 10000;
    while (SystemClock.uptimeMillis() < end) {
      java.util.concurrent.atomic.AtomicBoolean done =
          new java.util.concurrent.atomic.AtomicBoolean();
      runOnMainSync(() -> done.set(closing.isDestroyed()));
      if (done.get()) return;
      SystemClock.sleep(10);
    }
    throw new AssertionError("Activity did not close");
  }

  private void record(int trial, String operation, long start) {
    rows.append(
        String.format(
            Locale.ROOT, "%d,%s,%.3f\n", trial, operation, (System.nanoTime() - start) / 1e6));
  }
}
