package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Bitmap;
import android.util.LruCache;
import android.view.*;
import android.widget.*;
import java.util.concurrent.ExecutorService;
import java.util.function.IntConsumer;

final class PageThumbnails extends BaseAdapter {
  private final Activity activity;
  private final FixedDocument book;
  private final ExecutorService worker;
  private final ListView list;
  private final IntConsumer jump;
  private final int edge;
  private final LruCache<Integer, Bitmap> images = new LruCache<>(32);
  private final android.util.SparseBooleanArray failed = new android.util.SparseBooleanArray();
  private boolean open, busy, posted;

  PageThumbnails(Activity activity, FixedDocument book, ExecutorService worker, IntConsumer jump) {
    this.activity = activity;
    this.book = book;
    this.worker = worker;
    this.jump = jump;
    list = new ListView(activity);
    edge = Math.round(88 * activity.getResources().getDisplayMetrics().density);
  }

  void show(int page) {
    open = true;
    list.setAdapter(this);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Pages")
            .setView(list)
            .setNegativeButton("Close", null)
            .show();
    dialog.setOnDismissListener(
        d -> {
          open = false;
          images.evictAll();
        });
    list.setOnItemClickListener(
        (parent, row, index, id) -> {
          dialog.dismiss();
          jump.accept(index + 1);
        });
    list.setSelection(page);
  }

  public int getCount() {
    return book.count;
  }

  public Integer getItem(int position) {
    return position;
  }

  public long getItemId(int position) {
    return position;
  }

  public View getView(int page, View convert, ViewGroup parent) {
    LinearLayout row;
    if (convert == null) {
      row = new LinearLayout(activity);
      row.setGravity(Gravity.CENTER_VERTICAL);
      int pad = edge / 12;
      row.setPadding(pad, pad, pad, pad);
      ImageView image = new ImageView(activity);
      image.setScaleType(ImageView.ScaleType.FIT_CENTER);
      row.addView(image, new LinearLayout.LayoutParams(edge, edge));
      TextView label = new TextView(activity);
      label.setPadding(pad, 0, 0, 0);
      row.addView(label);
    } else row = (LinearLayout) convert;
    ((ImageView) row.getChildAt(0)).setImageBitmap(images.get(page));
    ((TextView) row.getChildAt(1))
        .setText("Page " + (page + 1) + (failed.get(page) ? " · Preview unavailable" : ""));
    if (!posted && !busy && open) {
      posted = true;
      list.post(this::loadVisible);
    }
    return row;
  }

  private void loadVisible() {
    posted = false;
    if (!open || busy || activity.isDestroyed() || activity.isFinishing()) return;
    for (int i = list.getFirstVisiblePosition(); i <= list.getLastVisiblePosition(); i++) {
      if (images.get(i) != null || failed.get(i)) continue;
      busy = true;
      final int page = i;
      worker.execute(
          () -> {
            Bitmap image;
            try {
              image = book.thumbnail(page, Math.min(edge * 2, 320));
            } catch (Exception e) {
              image = null;
            }
            final Bitmap result = image;
            activity.runOnUiThread(
                () -> {
                  busy = false;
                  if (!open || activity.isDestroyed() || activity.isFinishing()) return;
                  if (result == null) failed.put(page, true);
                  else images.put(page, result);
                  notifyDataSetChanged();
                });
          });
      break;
    }
  }
}
