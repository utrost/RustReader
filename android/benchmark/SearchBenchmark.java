package org.rustreader.app;

import android.app.Activity;
import android.app.Instrumentation;
import android.graphics.pdf.PdfRenderer;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.util.Base64;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
import java.util.Locale;
import java.util.stream.Stream;
import org.json.JSONArray;
import org.json.JSONObject;

/** One paired measurement through Find's production native calls using an isolated cache. */
public final class SearchBenchmark extends Instrumentation {
  private Bundle args;

  @Override
  public void onCreate(Bundle arguments) {
    super.onCreate(arguments);
    args = arguments;
    start();
  }

  private static final class Scan {
    int matches;
    long hash, first, full;

    void append(StringBuilder rows, String cache) {
      rows.append(
          String.format(
              Locale.ROOT,
              "1,first_%s,%.3f\n1,full_%s,%.3f\n",
              cache,
              first / 1000000.0,
              cache,
              full / 1000000.0));
    }
  }

  private Scan scan(File file, Path cache, String term, boolean pdf) throws Exception {
    try (ParcelFileDescriptor fd =
        ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)) {
      String identity = file.toURI().toString();
      String lib =
          new File(getTargetContext().getApplicationInfo().nativeLibraryDir, "libpdfium.so")
              .getAbsolutePath();
      long book =
          pdf
              ? Native.openPdf(fd.getFd(), lib, identity, cache.toString())
              : Native.open(fd.getFd(), identity, cache.toString());
      try {
        int count;
        if (pdf) {
          try (PdfRenderer doc =
              new PdfRenderer(ParcelFileDescriptor.dup(fd.getFileDescriptor()))) {
            count = doc.getPageCount();
          }
        } else {
          count = new JSONObject(Native.outline(book)).getJSONArray("chapters").length();
        }
        Scan scan = new Scan();
        long start = SystemClock.elapsedRealtimeNanos();
        Native.checkSearch(term, 0);
        for (int n = 0; n < count; n++) {
          int from = 0, units = 0;
          do {
            JSONArray batch =
                new JSONArray(Native.searchBatch(book, pdf, n, term, 0, from, units, 200, false));
            JSONArray hits = batch.getJSONArray(2);
            if (scan.matches == 0 && hits.length() > 0)
              scan.first = SystemClock.elapsedRealtimeNanos() - start;
            for (int i = 0; i < hits.length(); i++) {
              JSONArray hit = hits.getJSONArray(i);
              scan.hash = ((scan.hash * 31 + n) * 31 + hit.getInt(0)) * 31 + hit.getInt(1);
            }
            scan.matches += hits.length();
            int next = batch.getInt(0);
            if (next >= 0 && next <= from)
              throw new IllegalStateException("Find cursor did not advance");
            from = next;
            units = batch.getInt(1);
          } while (from >= 0);
        }
        scan.full = SystemClock.elapsedRealtimeNanos() - start;
        if (scan.matches == 0)
          throw new IllegalArgumentException("The term had no matches in this book.");
        return scan;
      } finally {
        Native.close(book);
      }
    }
  }

  @Override
  public void onStart() {
    Bundle result = new Bundle();
    try {
      String name = args.getString("file", "");
      if (!name.equals("search-benchmark.pdf") && !name.equals("search-benchmark.epub"))
        throw new IllegalArgumentException("Expected a staged PDF or EPUB");
      String term =
          new String(
              Base64.decode(args.getString("term", ""), Base64.URL_SAFE), StandardCharsets.UTF_8);
      if (term.trim().isEmpty()) throw new IllegalArgumentException("Enter a search term");
      File file = new File(getTargetContext().getExternalFilesDir(null), name);
      Path cache =
          Files.createTempDirectory(getTargetContext().getCacheDir().toPath(), "search-benchmark-");
      try {
        boolean pdf = name.endsWith(".pdf");
        Scan empty = scan(file, cache, term, pdf), reopened = scan(file, cache, term, pdf);
        if (empty.matches != reopened.matches || empty.hash != reopened.hash)
          throw new IllegalStateException("Reopened Find returned different occurrences");
        StringBuilder rows = new StringBuilder();
        empty.append(rows, "empty");
        reopened.append(rows, "reopened");
        result.putString("timings", rows.toString().trim());
        result.putInt("matches", empty.matches);
      } finally {
        try (Stream<Path> files = Files.walk(cache)) {
          for (Path path : files.sorted(Comparator.reverseOrder()).toArray(Path[]::new))
            Files.delete(path);
        }
      }
      finish(Activity.RESULT_OK, result);
    } catch (Exception failure) {
      result.putString("error", failure.toString());
      finish(Activity.RESULT_CANCELED, result);
    }
  }
}
