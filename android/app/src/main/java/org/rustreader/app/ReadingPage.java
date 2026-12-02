package org.rustreader.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.text.Layout;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.view.MotionEvent;
import android.view.View;
import java.util.Arrays;

final class ReadingPage extends View {
  private final TextPaint paint = new TextPaint(Paint.ANTI_ALIAS_FLAG);
  private final int margin;
  private String text = "";
  private StaticLayout layout;
  private int[] starts = {0};
  private int anchor;
  private int page;
  private float downX;
  private float downY;

  interface Listener {
    void turn(boolean forward);

    void pageChanged(int number, int total);
  }

  private final Listener listener;

  ReadingPage(Context context, Listener listener) {
    super(context);
    this.listener = listener;
    margin = Math.round(18 * getResources().getDisplayMetrics().density);
    paint.setColor(0xff171717);
    paint.setTypeface(Typeface.SERIF);
    setBackgroundColor(0xfffaf9f4);
    setClickable(true);
  }

  void font(int sp) {
    paint.setTextSize(sp * getResources().getDisplayMetrics().scaledDensity);
    reflow();
  }

  void show(String value, int offset) {
    text = value;
    anchor = Math.max(0, Math.min(value.length(), offset));
    reflow();
  }

  int anchor() {
    return anchor;
  }

  boolean step(boolean forward) {
    int next = page + (forward ? 1 : -1);
    if (next < 0 || next >= starts.length) return false;
    page = next;
    anchor = starts[page];
    update();
    return true;
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    reflow();
  }

  private void reflow() {
    int width = getWidth() - 2 * margin, height = getHeight() - 2 * margin;
    if (width <= 0 || height <= 0) return;
    layout =
        StaticLayout.Builder.obtain(text, 0, text.length(), paint, width)
            .setIncludePad(false)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .build();
    int lines = layout.getLineCount();
    int[] ends = new int[lines], bottoms = new int[lines];
    for (int i = 0; i < lines; i++) {
      ends[i] = layout.getLineEnd(i);
      bottoms[i] = layout.getLineBottom(i);
    }
    starts = Native.pages(ends, bottoms, height);
    page = Arrays.binarySearch(starts, anchor);
    if (page < 0) page = Math.max(0, -page - 2);
    update();
  }

  void refreshStatus() {
    listener.pageChanged(page + 1, starts.length);
  }

  private void update() {
    listener.pageChanged(page + 1, starts.length);
    int end = page + 1 < starts.length ? starts[page + 1] : text.length();
    setContentDescription(text.substring(starts[page], end));
    invalidate();
  }

  @Override
  protected void onDraw(Canvas canvas) {
    if (layout == null) return;
    int top = layout.getLineTop(layout.getLineForOffset(starts[page]));
    int bottom =
        page + 1 == starts.length
            ? layout.getHeight()
            : layout.getLineTop(layout.getLineForOffset(starts[page + 1]));
    canvas.save();
    canvas.translate(margin, margin);
    canvas.clipRect(0, 0, layout.getWidth(), Math.min(getHeight() - 2 * margin, bottom - top));
    canvas.translate(0, -top);
    layout.draw(canvas);
    canvas.restore();
  }

  @Override
  public boolean onTouchEvent(MotionEvent event) {
    if (event.getAction() == MotionEvent.ACTION_DOWN) {
      downX = event.getX();
      downY = event.getY();
      return true;
    }
    if (event.getAction() == MotionEvent.ACTION_UP) {
      if (Math.abs(event.getY() - downY) < margin * 2) {
        performClick();
        float dx = event.getX() - downX;
        listener.turn(Math.abs(dx) > margin ? dx < 0 : event.getX() >= getWidth() / 2f);
      }
      return true;
    }
    return super.onTouchEvent(event);
  }

  @Override
  public boolean performClick() {
    super.performClick();
    return true;
  }
}
