package org.rustreader.app;

import android.app.*;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.widget.*;
import java.util.concurrent.*;

public final class FixedActivity extends Activity
    implements SpreadView.Listener, ReadingWindow.Listener {
  private ReadingWindow window;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private FixedDocument document;
  private PdfTools tools;
  private SpreadView view;
  private TextView status;
  private Button toggle;
  private SharedPreferences prefs;
  private String prefix;
  private int page, count;
  private volatile int ticket;
  private boolean spread, ready, fitPage;
  private float zoom = 1, x, y;

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    Uri uri = getIntent().getData();
    if (uri == null) {
      finish();
      return;
    }
    DocumentAccess.cleanStaleCopies(this);
    prefs = getSharedPreferences("reader", MODE_PRIVATE);
    boolean fileManager = Intent.ACTION_VIEW.equals(getIntent().getAction());
    if (fileManager) {
      DocumentAccess.retain(this, uri);
      prefs.edit().putString("last", uri.toString()).apply();
    }
    LinearLayout root = new LinearLayout(this);
    root.setOrientation(LinearLayout.VERTICAL);
    root.setOnApplyWindowInsetsListener(
        (v, i) -> {
          v.setPadding(
              i.getSystemWindowInsetLeft(),
              i.getSystemWindowInsetTop(),
              i.getSystemWindowInsetRight(),
              i.getSystemWindowInsetBottom());
          return i;
        });
    LinearLayout top = new LinearLayout(this);
    root.addView(top);
    if (fileManager) button(top, "Open", this::pick);
    else button(top, "Books", this::finish);
    toggle =
        button(
            top,
            "Spread",
            () -> {
              if (document != null) {
                spread = !spread;
                x = y = 0;
                render();
              }
            });
    button(top, "Fit width", () -> view.fit(false));

    button(
        top,
        "Details",
        () -> {
          if (tools != null) tools.inspect(false, document.name);
          else if (document != null)
            new AlertDialog.Builder(this)
                .setTitle("Book details")
                .setMessage(document.details)
                .setPositiveButton("Close", null)
                .show();
        });
    button(
        top,
        "More",
        () -> {
          if (document == null) return;
          String[] choices =
              tools == null
                  ? new String[] {"Fit page", "Hide controls", "Reading options"}
                  : new String[] {
                    "Fit page", "Hide controls", "Reading options", "Contents", "Find in PDF"
                  };
          new AlertDialog.Builder(this)
              .setItems(
                  choices,
                  (dialog, i) -> {
                    switch (i) {
                      case 0:
                        view.fit(true);
                        break;
                      case 1:
                        window.toggle();
                        break;
                      case 2:
                        window.options();
                        break;
                      case 3:
                        tools.inspect(true, document.name);
                        break;
                      case 4:
                        tools.find(count);
                        break;
                    }
                  })
              .show();
        });
    view = new SpreadView(this, this);
    root.addView(view, new LinearLayout.LayoutParams(-1, 0, 1));
    LinearLayout bottom = new LinearLayout(this);
    root.addView(bottom);
    button(bottom, "‹", () -> turn(false));
    status = new TextView(this);
    status.setGravity(Gravity.CENTER);
    bottom.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
    status.setOnClickListener(v -> jump());
    button(bottom, "Go to", this::jump);
    button(bottom, "›", () -> turn(true));
    setContentView(root);
    window = new ReadingWindow(this, top, bottom, this);
    contrast(window.highContrast());
    if (state != null && state.getBoolean("focus")) window.toggle();
    status.setText("Opening…");
    worker.execute(
        () -> {
          try {
            FixedDocument opened = new FixedDocument(this, uri);
            runOnUiThread(
                () -> {
                  if (isDestroyed()) {
                    opened.close();
                    return;
                  }
                  document = opened;
                  android.os.ParcelFileDescriptor textFd = opened.takeTextDescriptor();
                  if (textFd != null) tools = new PdfTools(this, textFd);
                  prefix = opened.identity + "#";
                  page = Math.max(0, prefs.getInt(prefix + "page", 0));
                  spread = prefs.getBoolean(prefix + "spread", false);
                  fitPage = prefs.getBoolean(prefix + "fitPage", false);
                  zoom = prefs.getFloat(prefix + "zoom", 1);
                  x = prefs.getFloat(prefix + "x", 0);
                  y = prefs.getFloat(prefix + "y", 0);

                  count = opened.count;
                  page = Math.min(page, count - 1);
                  render();
                });
          } catch (Exception e) {
            runOnUiThread(() -> error(e));
          }
        });
  }

  private void pick() {
    startActivityForResult(DocumentAccess.picker(), 1);
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    super.onActivityResult(request, result, data);
    if (request == 1 && result == RESULT_OK && data != null && data.getData() != null) {
      Uri selected = data.getData();
      DocumentAccess.retain(this, selected);
      startActivity(
          new Intent(this, ReaderActivity.class)
              .setData(selected)
              .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
    }
  }

  @Override
  protected void onSaveInstanceState(Bundle state) {
    super.onSaveInstanceState(state);
    state.putBoolean("focus", window.hidden());
  }

  private Button button(LinearLayout row, String text, Runnable run) {
    Button b = new Button(this);
    b.setText(text);
    b.setAllCaps(false);
    b.setMinWidth(0);
    b.setMinimumWidth(0);
    row.addView(b);
    b.setOnClickListener(v -> run.run());
    return b;
  }

  private int start() {
    return !spread || page == 0 ? page : 1 + 2 * ((page - 1) / 2);
  }

  private int end() {
    int s = start();
    return Math.min(count, s + ((spread && s != 0) ? 2 : 1));
  }

  private void render() {
    ready = false;
    renderViewport();
  }

  @Override
  public void viewportChanged() {
    renderViewport();
  }

  private void renderViewport() {
    if (document == null || view.getWidth() == 0 || view.getHeight() == 0) return;
    int width = view.getWidth(), height = view.getHeight();
    float level = zoom;
    boolean fit = fitPage;
    int id = ++ticket, first = start(), last = end();
    FixedDocument doc = document;
    toggle.setText(spread ? "Single page" : "Two pages");
    if (!ready)
      status.postDelayed(
          () -> {
            if (id == ticket && !ready && !isDestroyed())
              status.setText("Loading " + (first + 1) + "…");
          },
          250);
    worker.execute(
        () -> {
          try {
            if (id != ticket) return;
            FixedDocument.PageImage[] images = doc.render(first, last, width, height, level, fit);
            runOnUiThread(
                () -> {
                  if (id != ticket || isDestroyed()) return;
                  view.show(first, images, zoom, x, y, fitPage);
                  ready = true;
                  status.setText(
                      (first + 1) + (last > first + 1 ? "–" + last : "") + " of " + count);
                  view.setContentDescription("Page " + status.getText());
                  moved();
                });
          } catch (Exception e) {
            runOnUiThread(
                () -> {
                  if (id == ticket) error(e);
                });
          }
        });
  }

  @Override
  public void contrast(boolean high) {
    view.setBackgroundColor(high ? 0xffffffff : 0xffdeded8);
  }

  @Override
  public void toggleControls() {
    if (document != null) window.toggle();
  }

  @Override
  public boolean dispatchKeyEvent(android.view.KeyEvent event) {
    if (window != null && document != null && window.key(event)) return true;
    return super.dispatchKeyEvent(event);
  }

  @Override
  public void onBackPressed() {
    if (window != null && window.hidden()) window.toggle();
    else super.onBackPressed();
  }

  @Override
  public void turn(boolean forward) {
    if (document == null) return;
    if (forward) {
      if (end() >= count) return;
      page = end();
    } else {
      if (start() == 0) return;
      page = start() - 1;
      page = start();
    }
    x = y = 0;
    render();
  }

  void goToPage(int number) {
    if (number < 1 || number > count) throw new IllegalArgumentException("Invalid page");
    page = number - 1;
    x = y = 0;
    render();
  }

  void highlight(int target, float[] bounds) {
    if (target >= start() && target < end()) view.highlight(target, bounds);
  }

  private void jump() {
    if (document == null) return;
    EditText input = new EditText(this);
    input.setInputType(InputType.TYPE_CLASS_NUMBER);
    input.setText(Integer.toString(page + 1));
    input.selectAll();
    new AlertDialog.Builder(this)
        .setTitle("Page (1–" + count + ")")
        .setView(input)
        .setPositiveButton(
            "Go",
            (d, w) -> {
              try {
                int n = Integer.parseInt(input.getText().toString());
                goToPage(n);
              } catch (IllegalArgumentException e) {
                Toast.makeText(this, "Enter a page from 1 to " + count, Toast.LENGTH_SHORT).show();
              }
            })
        .setNegativeButton("Cancel", null)
        .show();
  }

  @Override
  public void moved() {
    if (!ready) return;
    fitPage = view.fitsPage();
    zoom = view.zoom();
    x = view.x();
    y = view.y();
    prefs
        .edit()
        .putInt(prefix + "page", page)
        .putBoolean(prefix + "spread", spread)
        .putBoolean(prefix + "fitPage", fitPage)
        .putFloat(prefix + "zoom", zoom)
        .putFloat(prefix + "x", x)
        .putFloat(prefix + "y", y)
        .apply();
  }

  private void error(Exception e) {
    if (isDestroyed()) return;
    status.setText("Page unavailable");
    new AlertDialog.Builder(this)
        .setTitle("Reading error")
        .setMessage(e.getMessage())
        .setPositiveButton("Close", null)
        .show();
  }

  @Override
  protected void onPause() {
    moved();
    super.onPause();
  }

  @Override
  protected void onDestroy() {
    ++ticket;
    if (tools != null) tools.close();
    FixedDocument old = document;
    if (old != null) worker.execute(old::close);
    worker.shutdown();
    super.onDestroy();
  }
}
