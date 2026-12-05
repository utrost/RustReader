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

  void show(
      long id, int firstPage, int lastPage, int count, boolean fromFind, boolean includeEmbedded) {
    if (job != null) {
      job.showProgress();
      return;
    }
    SectionRange range = new SectionRange(activity, firstPage + 1, lastPage + 1, count);
    android.content.SharedPreferences prefs = Positions.app(activity);
    String saved = prefs.getString("ocr-language", "eng");
    String[] codes = {"eng", "deu", "eng+deu"};
    String[] labels = {"English", "German", "English + German"};
    RadioGroup languages = new RadioGroup(activity);
    for (int i = 0; i < codes.length; i++) {
      RadioButton option = new RadioButton(activity);
      option.setId(android.view.View.generateViewId());
      option.setText(labels[i]);
      option.setTag(codes[i]);
      languages.addView(option);
      if (codes[i].equals(saved)) languages.check(option.getId());
    }
    range.addView(languages);
    CheckBox include = new CheckBox(activity);
    include.setText("Use OCR on pages with embedded text");
    include.setChecked(includeEmbedded);
    range.addView(include);
    ScrollView scroll = new ScrollView(activity);
    scroll.addView(range);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Recognize scanned pages")
            .setView(scroll)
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
                      RadioButton chosen =
                          languages.findViewById(languages.getCheckedRadioButtonId());
                      String lang = chosen == null ? "eng" : (String) chosen.getTag();
                      prefs.edit().putString("ocr-language", lang).apply();
                      job = new Job(id, bounds[0], bounds[1], lang, fromFind, include.isChecked());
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
    final boolean fromFind, includeEmbedded;
    final AtomicBoolean cancelled = new AtomicBoolean();
    volatile int current;
    AlertDialog progress;
    TessBaseAPI running;

    Job(long id, int first, int last, String lang, boolean fromFind, boolean includeEmbedded) {
      this.id = id;
      this.first = current = first;
      this.last = last;
      language = lang;
      this.fromFind = fromFind;
      this.includeEmbedded = includeEmbedded;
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
              .setMessage(SectionRange.progress("Page", first, current, last))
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
        File data;
        if (language.equals("eng+deu")) {
          data = model("eng");
          model("deu");
        } else data = model(language);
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
                  progress.setMessage(SectionRange.progress("Page", first, current, last));
              });
          if (first != last && !Native.needsOcr(id, page, language, includeEmbedded)) {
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
              text = Native.storeOcr(id, page, hocr, language, includeEmbedded);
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
      final boolean one = !fromFind && first == last && recognized == 1 && !cancelled.get();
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
