package com.srlky0088.payvand;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

public final class MainActivity extends Activity {
    private static final int OPEN_DOCUMENT_REQUEST = 41;

    private LinearLayout root;
    private TextView status;
    private Typeface persianTypeface;
    private int basePadding;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        getWindow().setStatusBarColor(Color.rgb(6, 8, 7));
        getWindow().setNavigationBarColor(Color.rgb(6, 8, 7));

        try {
            persianTypeface = Typeface.createFromAsset(getAssets(), "fonts/Vazirmatn-Regular.ttf");
        } catch (RuntimeException ignored) {
            persianTypeface = Typeface.create("sans-serif", Typeface.NORMAL);
        }

        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        root.setTextDirection(View.TEXT_DIRECTION_RTL);
        root.setBackgroundColor(Color.rgb(6, 8, 7));
        basePadding = dp(20);
        root.setPadding(basePadding, basePadding, basePadding, basePadding);

        TextView title = text("پیوند", 28, Color.rgb(36, 234, 135), true);
        title.setGravity(Gravity.RIGHT | Gravity.CENTER_VERTICAL);
        root.addView(title, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(58)));

        TextView description = text(
                "ساخت، امضا و بررسی اسناد الکترونیکی؛ محلی و آفلاین",
                14, Color.rgb(141, 154, 146), false);
        description.setGravity(Gravity.RIGHT);
        description.setPadding(0, 0, 0, dp(18));
        root.addView(description);

        TextView fieldLabel = text("عنوان آزمایشی سند", 14, Color.rgb(238, 244, 240), false);
        fieldLabel.setGravity(Gravity.RIGHT);
        root.addView(fieldLabel);

        EditText titleInput = new EditText(this);
        titleInput.setSingleLine(true);
        titleInput.setHint("عنوان سند را وارد کنید");
        titleInput.setTextDirection(View.TEXT_DIRECTION_RTL);
        titleInput.setTextAlignment(View.TEXT_ALIGNMENT_VIEW_END);
        titleInput.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        titleInput.setTypeface(persianTypeface);
        titleInput.setTextColor(Color.rgb(238, 244, 240));
        titleInput.setHintTextColor(Color.rgb(141, 154, 146));
        titleInput.setBackgroundTintList(android.content.res.ColorStateList.valueOf(
                Color.rgb(36, 234, 135)));
        root.addView(titleInput, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(58)));

        Button coreButton = button("آزمایش هسته Rust");
        coreButton.setOnClickListener(view -> {
            try {
                boolean healthy = NativeBridge.nativeCoreSelfCheck();
                status.setText(healthy
                        ? "اتصال JNI موفق است؛ هسته Rust برچسب «قرارداد» را برگرداند."
                        : "هسته Rust پاسخ مورد انتظار را برنگرداند.");
            } catch (UnsatisfiedLinkError error) {
                status.setText("کتابخانه بومی هسته بارگذاری نشد.");
            }
        });
        root.addView(coreButton, buttonLayout());

        Button openButton = button("انتخاب PDF با انتخابگر Android");
        openButton.setOnClickListener(view -> openPdf());
        root.addView(openButton, buttonLayout());

        status = text("نمونه اولیه رابط بومی اندروید آماده است.", 14,
                Color.rgb(141, 154, 146), false);
        status.setGravity(Gravity.RIGHT);
        status.setPadding(dp(12), dp(12), dp(12), dp(12));
        status.setBackgroundColor(Color.rgb(16, 20, 17));
        root.addView(status, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        scroll.addView(root);

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            getWindow().setDecorFitsSystemWindows(false);
            root.setOnApplyWindowInsetsListener((view, insets) -> {
                Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
                Insets ime = insets.getInsets(WindowInsets.Type.ime());
                int bottom = Math.max(bars.bottom, ime.bottom);
                view.setPadding(
                        basePadding + bars.left,
                        basePadding + bars.top,
                        basePadding + bars.right,
                        basePadding + bottom);
                return insets;
            });
        }

        setContentView(scroll);
        // Exercise the real JNI boundary during the G0 smoke test.
        coreButton.performClick();
    }

    private void openPdf() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("application/pdf");
        startActivityForResult(intent, OPEN_DOCUMENT_REQUEST);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != OPEN_DOCUMENT_REQUEST) {
            return;
        }
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            status.setText("انتخاب فایل لغو شد.");
            return;
        }

        Uri uri = data.getData();
        String displayName = "سند انتخاب شد";
        try (Cursor cursor = getContentResolver().query(
                uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0) {
                    displayName = cursor.getString(column);
                }
            }
        } catch (RuntimeException ignored) {
            // Provider metadata is optional; the URI itself remains selected.
        }
        status.setText("انتخاب شد: " + displayName + "\nمنبع: Android ContentResolver");
    }

    private TextView text(String value, int sizeSp, int color, boolean bold) {
        TextView view = new TextView(this);
        view.setText(value);
        view.setTextSize(sizeSp);
        view.setTextColor(color);
        view.setGravity(Gravity.RIGHT);
        view.setTextDirection(View.TEXT_DIRECTION_RTL);
        view.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        view.setTypeface(persianTypeface, bold ? Typeface.BOLD : Typeface.NORMAL);
        return view;
    }

    private Button button(String label) {
        Button button = new Button(this);
        button.setText(label);
        button.setAllCaps(false);
        button.setTextSize(14);
        button.setTypeface(persianTypeface, Typeface.BOLD);
        button.setTextDirection(View.TEXT_DIRECTION_RTL);
        button.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        button.setTextColor(Color.rgb(3, 35, 19));
        button.setBackgroundTintList(android.content.res.ColorStateList.valueOf(
                Color.rgb(36, 234, 135)));
        return button;
    }

    private LinearLayout.LayoutParams buttonLayout() {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(54));
        params.topMargin = dp(10);
        params.bottomMargin = dp(6);
        return params;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
