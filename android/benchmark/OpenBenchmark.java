package org.rustreader.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;

// Run outside RustReader so the reader process can genuinely be cold.
public final class OpenBenchmark extends Activity {
  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    String name = getIntent().getStringExtra("file");
    if (BenchmarkFiles.allowed(name)) {
      String access = getIntent().getBooleanExtra("pipe", false) ? "pipe" : "seek";
      Uri uri =
          new Uri.Builder()
              .scheme("content")
              .authority("org.rustreader.benchmark.files")
              .appendPath(access)
              .appendPath(name)
              .build();
      Intent view =
          new Intent(Intent.ACTION_VIEW)
              .setDataAndType(uri, getContentResolver().getType(uri))
              .setPackage("org.rustreader.app")
              .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
      Log.i("ReaderBenchmark", "Open " + access + " " + name);
      startActivity(view);
    }
    finish();
  }
}
