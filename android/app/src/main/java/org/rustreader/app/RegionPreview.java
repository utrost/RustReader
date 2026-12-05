package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.view.KeyEvent;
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
  private float[] bounds, original;
  private final float[] draft = new float[4];
  private boolean moved, keyboard;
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
    setFocusable(true);
    setClickable(true);
    setContentDescription("Crop preview. Press Enter to adjust with the arrow keys.");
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
    float[] bounds = moved ? draft : this.bounds;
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
    for (int col = 0; col < 3; col++) {
      for (int row = 0; row < 3; row++) {
        float x = crop.left + crop.width() * col / 2, y = crop.top + crop.height() * row / 2;
        boolean centre = col == 1 && row == 1;
        float half = (centre ? 6 : 3.5f) * density;
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(0xffffffff);
        if (centre) canvas.drawCircle(x, y, half, paint);
        else canvas.drawRect(x - half, y - half, x + half, y + half, paint);
        paint.setColor(0xff172926);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(density);
        if (centre) {
          canvas.drawCircle(x, y, half, paint);
          canvas.drawLine(x - 4 * density, y, x + 4 * density, y, paint);
          canvas.drawLine(x, y - 4 * density, x, y + 4 * density, paint);
        } else canvas.drawRect(x - half, y - half, x + half, y + half, paint);
      }
    }
    if (isFocused()) {
      paint.setColor(0xff325e50);
      paint.setStrokeWidth(3 * density);
      canvas.drawRect(sheet, paint);
    }
  }

  @Override
  public boolean onTouchEvent(MotionEvent event) {
    float x = event.getX(), y = event.getY();
    switch (event.getActionMasked()) {
      case MotionEvent.ACTION_DOWN:
        if (!sheet.contains(x, y)) return false;
        downX = (x - sheet.left) / sheet.width();
        downY = (y - sheet.top) / sheet.height();
        original = bounds == null ? new float[4] : bounds.clone();
        tracking = true;
        moved = false;
        getParent().requestDisallowInterceptTouchEvent(true);
        return true;
      case MotionEvent.ACTION_MOVE:
      case MotionEvent.ACTION_UP:
        if (!tracking) return false;
        float toX = (x - sheet.left) / sheet.width(), toY = (y - sheet.top) / sheet.height();
        if (moved
            || Math.abs(toX - downX) * sheet.width() >= slop
            || Math.abs(toY - downY) * sheet.height() >= slop) {
          Native.adjustCrop(
              original,
              downX,
              downY,
              toX,
              toY,
              12 * density / sheet.width(),
              12 * density / sheet.height(),
              draft);
          moved = true;
          if (event.getActionMasked() == MotionEvent.ACTION_UP
              && draft[0] < draft[2]
              && draft[1] < draft[3]) changed.accept(draft);
          invalidate();
        }
        if (event.getActionMasked() == MotionEvent.ACTION_UP) {
          if (!moved) performClick();
          end();
        }
        return true;
      case MotionEvent.ACTION_CANCEL:
        end();
        return true;
      default:
        return false;
    }
  }

  @Override
  public boolean performClick() {
    super.performClick();
    keyboard = !keyboard;
    String help =
        keyboard
            ? "Arrow keys move the crop. Shift and arrows resize it. Press Enter to finish."
            : "Crop preview. Press Enter to adjust with the arrow keys.";
    setContentDescription(help);
    announceForAccessibility(help);
    return true;
  }

  @Override
  public boolean onKeyDown(int key, KeyEvent event) {
    if (key == KeyEvent.KEYCODE_ENTER || key == KeyEvent.KEYCODE_DPAD_CENTER) {
      if (event.getRepeatCount() == 0) performClick();
      return true;
    }
    if (keyboard && bounds != null && !event.isCtrlPressed() && !event.isAltPressed()) {
      float dx = 0, dy = 0;
      switch (key) {
        case KeyEvent.KEYCODE_DPAD_LEFT:
          dx = -.01f;
          break;
        case KeyEvent.KEYCODE_DPAD_RIGHT:
          dx = .01f;
          break;
        case KeyEvent.KEYCODE_DPAD_UP:
          dy = -.01f;
          break;
        case KeyEvent.KEYCODE_DPAD_DOWN:
          dy = .01f;
          break;
        default:
          return super.onKeyDown(key, event);
      }
      boolean size = event.isShiftPressed();
      float x = size ? bounds[2] : (bounds[0] + bounds[2]) * .5f;
      float y = size ? bounds[3] : (bounds[1] + bounds[3]) * .5f;
      Native.adjustCrop(bounds, x, y, x + dx, y + dy, .000001f, .000001f, draft);
      changed.accept(draft);
      return true;
    }
    return super.onKeyDown(key, event);
  }

  @Override
  protected void onFocusChanged(boolean focused, int direction, Rect previous) {
    super.onFocusChanged(focused, direction, previous);
    if (!focused) {
      keyboard = false;
      setContentDescription("Crop preview. Press Enter to adjust with the arrow keys.");
    }
    invalidate();
  }

  private void end() {
    tracking = false;
    moved = false;
    original = null;
    invalidate();
    getParent().requestDisallowInterceptTouchEvent(false);
  }
}
