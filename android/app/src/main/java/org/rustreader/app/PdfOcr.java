package org.rustreader.app;

import android.app.*;
import android.graphics.*;
import android.widget.*;
import com.googlecode.tesseract.android.TessBaseAPI;
import java.io.*;
import java.util.concurrent.atomic.AtomicBoolean;

/** Language data and recognition stay on this device. One job belongs to one open PDF. */
final class PdfOcr {
  private final FixedActivity activity;
  private Job job;
  private boolean closed;

  private final Runnable textChanged;

  PdfOcr(FixedActivity activity, Runnable textChanged) {
    this.textChanged = textChanged;
    this.activity = activity;
  }

  void show(long id, int current, int count) {
    if (job != null) {
      job.showProgress();
      return;
    }
    SectionRange range = new SectionRange(activity, current + 1, current + 1, count);
    RadioGroup languages = new RadioGroup(activity);
    languages.setOrientation(RadioGroup.HORIZONTAL);
    RadioButton english = new RadioButton(activity);
    english.setText("English");
    english.setChecked(true);
    RadioButton german = new RadioButton(activity);
    german.setText("German");
    languages.addView(english);
    languages.addView(german);
    english.setChecked(true);
    range.addView(languages);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Recognize scanned pages")
            .setView(range)
            .setPositiveButton("Recognize", null)
            .setNegativeButton("Cancel", null)
            .create();
    dialog.setOnShowListener(
        d ->
            dialog
                .getButton(AlertDialog.BUTTON_POSITIVE)
                .setOnClickListener(
                    v -> {
                      int[] bounds = range.read();
                      if (bounds == null) return;
                      dialog.dismiss();
                      job = new Job(id, bounds[0], bounds[1], german.isChecked() ? "deu" : "eng");
                      job.showProgress();
                      new Thread(job, "PDF OCR").start();
                    }));
    dialog.show();
  }

  private synchronized File model(String language) throws IOException {
    File root = new File(activity.getNoBackupFilesDir(), "ocr-fast-v1"),
        dir = new File(root, "tessdata");
    if (!dir.isDirectory() && !dir.mkdirs())
      throw new IOException("Cannot create OCR data directory");
    File target = new File(dir, language + ".traineddata");
    if (!target.isFile()) {
      File tmp = File.createTempFile(language, ".tmp", dir);
      try (InputStream in = activity.getAssets().open("tessdata/" + target.getName());
          FileOutputStream out = new FileOutputStream(tmp)) {
        byte[] chunk = new byte[65536];
        int n;
        while ((n = in.read(chunk)) != -1) out.write(chunk, 0, n);
        out.getFD().sync();
        if (!tmp.renameTo(target) && !target.isFile())
          throw new IOException("Cannot install OCR language data");
      } finally {
        tmp.delete();
      }
    }
    return root;
  }

  void close() {
    closed = true;
    if (job != null) {
      job.cancel();
      if (job.progress != null) job.progress.dismiss();
    }
  }

  private final class Job implements Runnable {
    final long id;
    final int first, last;
    final String language;
    final AtomicBoolean cancelled = new AtomicBoolean();
    volatile int current;
    AlertDialog progress;
    TessBaseAPI running;

    Job(long id, int first, int last, String lang) {
      this.id = id;
      this.first = current = first;
      this.last = last;
      language = lang;
    }

    synchronized void cancel() {
      cancelled.set(true);
      if (running != null) running.stop();
    }

    synchronized void working(TessBaseAPI api) {
      running = api;
    }

    void showProgress() {
      if (progress != null && progress.isShowing()) return;
      progress =
          new AlertDialog.Builder(activity)
              .setTitle("Recognizing text")
              .setMessage("Page " + current + " of " + last)
              .setNegativeButton("Cancel OCR", (d, w) -> cancel())
              .setPositiveButton("Keep reading", null)
              .create();
      progress.show();
    }

    public void run() {
      String text = "", error = null;
      int recognized = 0, skipped = 0, blank = 0;
      TessBaseAPI api = null;
      try {
        File data = model(language);
        api = new TessBaseAPI();
        if (!api.init(data.getAbsolutePath(), language))
          throw new IOException("Cannot load OCR language " + language);
        api.setPageSegMode(TessBaseAPI.PageSegMode.PSM_AUTO);
        for (int p = first; p <= last && !cancelled.get(); p++) {
          current = p;
          int page = p - 1;
          activity.runOnUiThread(
              () -> {
                if (progress != null && progress.isShowing())
                  progress.setMessage("Page " + current + " of " + last);
              });
          if (first != last && !Native.needsOcr(id, page, language)) {
            skipped++;
            continue;
          }
          File png = File.createTempFile("ocr-", ".png", activity.getCacheDir());
          Bitmap bmp = null;
          try {
            Native.extractFile(id, true, page, -2, png.getAbsolutePath());
            bmp = BitmapFactory.decodeFile(png.getAbsolutePath());
            if (bmp == null) throw new IOException("Could not read the rendered page");
            api.setImage(bmp);
            working(api);
            if (cancelled.get()) break;
            String hocr = api.getHOCRText(0);
            working(null);
            if (cancelled.get()) break;
            if (hocr == null || hocr.trim().isEmpty()) {
              blank++;
              continue;
            }
            try {
              text = Native.storeOcr(id, page, hocr, language);
              recognized++;
            } catch (IOException e) {
              if ("OCR found no words on this page.".equals(e.getMessage())) blank++;
              else throw e;
            }
          } finally {
            working(null);
            api.clear();
            if (bmp != null) bmp.recycle();
            png.delete();
          }
        }
      } catch (IOException | RuntimeException | LinkageError e) {
        error = e.getMessage();
      } finally {
        working(null);
        if (api != null) api.recycle();
      }
      final String result = text;
      final String summary =
          error != null
              ? error
              : (cancelled.get() ? "OCR cancelled" : "OCR complete")
                  + " · "
                  + recognized
                  + " recognized · "
                  + skipped
                  + " searchable · "
                  + blank
                  + " blank";
      final boolean hasNewText = recognized > 0;
      final boolean one = first == last && recognized == 1 && !cancelled.get();
      activity.runOnUiThread(
          () -> {
            if (progress != null) progress.dismiss();
            job = null;
            if (closed || activity.isFinishing() || activity.isDestroyed()) return;
            if (hasNewText) textChanged.run();
            if (one)
              new AlertDialog.Builder(activity)
                  .setTitle("Recognized text · Page " + first)
                  .setMessage(result)
                  .setNegativeButton("Close", null)
                  .setPositiveButton(
                      "Copy text",
                      (d, w) ->
                          activity.applySelection(first - 1, PageActions.Action.COPY, result, null))
                  .show();
            else Toast.makeText(activity, summary, Toast.LENGTH_LONG).show();
          });
    }
  }
}
