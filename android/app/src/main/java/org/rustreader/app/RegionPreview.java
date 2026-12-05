package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import java.util.function.Consumer;

/** Maps a crop to the full physical page, independently of reading zoom and spread order. */
final class RegionPreview extends View {
  private final Bitmap page;
  private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
  private final RectF sheet = new RectF(), crop = new RectF();
  private final float density;
  private final int slop;
  private float[] bounds, draft;
  private final Consumer<float[]> changed;
  private float downX, downY;
  private boolean tracking;

  RegionPreview(Context context, Bitmap page, float[] bounds, Consumer<float[]> changed) {
    super(context);
    this.page = page;
    this.bounds = bounds;
    this.changed = changed;
    density = getResources().getDisplayMetrics().density;
    slop = ViewConfiguration.get(context).getScaledTouchSlop();
    setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
  }

  void bounds(float[] values) {
    bounds = values;
    invalidate();
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldWidth, int oldHeight) {
    float margin = 4 * density;
    float scale = Math.min((w - 2 * margin) / page.getWidth(), (h - 2 * margin) / page.getHeight());
    float x = page.getWidth() * scale / 2, y = page.getHeight() * scale / 2;
    sheet.set(w / 2f - x, h / 2f - y, w / 2f + x, h / 2f + y);
  }

  @Override
  protected void onDraw(Canvas canvas) {
    paint.setStyle(Paint.Style.FILL);
    paint.setColor(0xffffffff);
    canvas.drawBitmap(page, null, sheet, paint);
    float[] bounds = draft != null ? draft : this.bounds;
    if (bounds == null) return;
    crop.set(
        sheet.left + bounds[0] * sheet.width(),
        sheet.top + bounds[1] * sheet.height(),
        sheet.left + bounds[2] * sheet.width(),
        sheet.top + bounds[3] * sheet.height());
    paint.setColor(0x86000000);
    canvas.drawRect(sheet.left, sheet.top, sheet.right, crop.top, paint);
    canvas.drawRect(sheet.left, crop.bottom, sheet.right, sheet.bottom, paint);
    canvas.drawRect(sheet.left, crop.top, crop.left, crop.bottom, paint);
    canvas.drawRect(crop.right, crop.top, sheet.right, crop.bottom, paint);
    paint.setStyle(Paint.Style.STROKE);
    paint.setColor(0xff172926);
    paint.setStrokeWidth(3 * density);
    canvas.drawRect(crop, paint);
    paint.setColor(0xffffffff);
    paint.setStrokeWidth(density);
    canvas.drawRect(crop, paint);
  }

  @Override
  public boolean onTouchEvent(MotionEvent event) {
    float x = event.getX(), y = event.getY();
    switch (event.getActionMasked()) {
      case MotionEvent.ACTION_DOWN:
        if (!sheet.contains(x, y)) return false;
        downX = x;
        downY = y;
        tracking = true;
        getParent().requestDisallowInterceptTouchEvent(true);
        return true;
      case MotionEvent.ACTION_MOVE:
      case MotionEvent.ACTION_UP:
        if (!tracking) return false;
        if (Math.abs(x - downX) >= slop && Math.abs(y - downY) >= slop) {
          x = Math.max(sheet.left, Math.min(sheet.right, x));
          y = Math.max(sheet.top, Math.min(sheet.bottom, y));
          draft =
              new float[] {
                (Math.min(x, downX) - sheet.left) / sheet.width(),
                (Math.min(y, downY) - sheet.top) / sheet.height(),
                (Math.max(x, downX) - sheet.left) / sheet.width(),
                (Math.max(y, downY) - sheet.top) / sheet.height()
              };
          // A single update keeps the text cursor stable while the user is dragging.
          if (event.getActionMasked() == MotionEvent.ACTION_UP) changed.accept(draft);
          invalidate();
        }
        if (event.getActionMasked() == MotionEvent.ACTION_UP) end();
        return true;
      case MotionEvent.ACTION_CANCEL:
        end();
        return true;
      default:
        return false;
    }
  }

  private void end() {
    tracking = false;
    draft = null;
    invalidate();
    getParent().requestDisallowInterceptTouchEvent(false);
  }
}
