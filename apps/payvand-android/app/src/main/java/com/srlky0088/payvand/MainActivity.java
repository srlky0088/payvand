package com.srlky0088.payvand;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;

public final class MainActivity extends Activity {
    private static final int OPEN_DOCUMENT_REQUEST = 41;

    private LinearLayout root;
    private TextView status;
    private TextView documents;
    private Button coreButton;
    private EditText titleInput;
    private EditText subjectInput;
    private EditText bodyInput;
    private Spinner kindSpinner;
    private Typeface persianTypeface;
    private int basePadding;

    private static final String[] KIND_KEYS = {
        "agreement", "commitment", "request", "consent",
        "declaration", "notice", "minutes", "other"
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        getWindow().setStatusBarColor(Color.rgb(6, 8, 7));
        getWindow().setNavigationBarColor(Color.rgb(6, 8, 7));
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);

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
                "ساخت و نگهداری اسناد الکترونیکی؛ محلی و آفلاین",
                14, Color.rgb(141, 154, 146), false);
        description.setGravity(Gravity.RIGHT);
        description.setPadding(0, 0, 0, dp(14));
        root.addView(description);

        root.addView(text("نوع سند", 14, Color.rgb(238, 244, 240), false));
        kindSpinner = new Spinner(this);
        String[] kindLabels = {
            "توافق‌نامه / قرارداد", "تعهدنامه", "درخواست", "رضایت‌نامه",
            "اظهارنامه", "اطلاعیه", "صورت‌جلسه", "سایر"
        };
        ArrayAdapter<String> adapter = new ArrayAdapter<String>(
                this, android.R.layout.simple_spinner_item, kindLabels) {
            private TextView styleItem(View view, boolean dropdown) {
                TextView label = (TextView) view;
                label.setTextColor(Color.rgb(238, 244, 240));
                label.setTextSize(15);
                label.setGravity(Gravity.RIGHT | Gravity.CENTER_VERTICAL);
                label.setTypeface(persianTypeface);
                label.setPadding(dp(12), dp(8), dp(12), dp(8));
                label.setBackgroundColor(dropdown
                        ? Color.rgb(24, 29, 25) : Color.rgb(16, 20, 17));
                label.setTextDirection(View.TEXT_DIRECTION_RTL);
                label.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
                return label;
            }

            @Override
            public View getView(int position, View convertView, android.view.ViewGroup parent) {
                return styleItem(super.getView(position, convertView, parent), false);
            }

            @Override
            public View getDropDownView(
                    int position, View convertView, android.view.ViewGroup parent) {
                return styleItem(super.getDropDownView(position, convertView, parent), true);
            }
        };
        kindSpinner.setAdapter(adapter);
        root.addView(kindSpinner, fieldLayout());

        root.addView(text("عنوان سند", 14, Color.rgb(238, 244, 240), false));
        titleInput = edit("عنوان سند را وارد کنید", true, 1);
        root.addView(titleInput, fieldLayout());

        root.addView(text("موضوع", 14, Color.rgb(238, 244, 240), false));
        subjectInput = edit("موضوع یا توضیح کوتاه", true, 1);
        root.addView(subjectInput, fieldLayout());

        root.addView(text("متن سند", 14, Color.rgb(238, 244, 240), false));
        bodyInput = edit("متن سند را بنویسید…", false, 4);
        root.addView(bodyInput, fieldLayout());

        Button createButton = button("ذخیرهٔ سند");
        createButton.setOnClickListener(view -> createDocument());
        root.addView(createButton, buttonLayout());

        Button refreshButton = button("نوسازی فهرست اسناد");
        refreshButton.setOnClickListener(view -> refreshDocuments());
        root.addView(refreshButton, buttonLayout());

        coreButton = button("بررسی هسته Rust و تعداد هویت‌ها");
        coreButton.setContentDescription("payvand-jni-pending");
        coreButton.setOnClickListener(view -> checkCore());
        root.addView(coreButton, buttonLayout());

        Button openButton = button("انتخاب PDF با انتخابگر Android");
        openButton.setOnClickListener(view -> openPdf());
        root.addView(openButton, buttonLayout());

        status = text("اطلاعات سند در فضای خصوصی برنامه ذخیره می‌شود.", 14,
                Color.rgb(36, 234, 135), false);
        status.setPadding(dp(12), dp(12), dp(12), dp(12));
        status.setBackgroundColor(Color.rgb(16, 20, 17));
        LinearLayout.LayoutParams statusParams = fieldLayout();
        statusParams.topMargin = dp(12);
        root.addView(status, statusParams);

        documents = text("در حال خواندن اسناد…", 14,
                Color.rgb(238, 244, 240), false);
        documents.setPadding(dp(12), dp(12), dp(12), dp(12));
        documents.setBackgroundColor(Color.rgb(10, 13, 11));
        LinearLayout.LayoutParams documentsParams = fieldLayout();
        documentsParams.topMargin = dp(12);
        root.addView(documents, documentsParams);

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setClipToPadding(false);
        scroll.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        scroll.addView(root);

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            getWindow().setDecorFitsSystemWindows(false);
            root.setOnApplyWindowInsetsListener((view, insets) -> {
                Insets safe = insets.getInsets(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.ime());
                view.setPadding(
                        basePadding + safe.left,
                        basePadding + safe.top,
                        basePadding + safe.right,
                        basePadding + safe.bottom);
                return insets;
            });
        }

        setContentView(scroll);
        refreshDocuments();
        checkCore();
    }

    private void createDocument() {
        String title = titleInput.getText().toString().trim();
        if (title.isEmpty()) {
            status.setText("عنوان سند را وارد کنید.");
            titleInput.requestFocus();
            return;
        }

        try {
            String result = NativeBridge.nativeCreateDocument(
                    getFilesDir().getAbsolutePath(),
                    title,
                    subjectInput.getText().toString(),
                    bodyInput.getText().toString(),
                    KIND_KEYS[kindSpinner.getSelectedItemPosition()]);
            status.setText(result);
            titleInput.setText("");
            subjectInput.setText("");
            bodyInput.setText("");
            refreshDocuments();
        } catch (UnsatisfiedLinkError error) {
            status.setText("اتصال به هستهٔ Rust برقرار نشد.");
        }
    }

    private void refreshDocuments() {
        try {
            documents.setText(NativeBridge.nativeListDocuments(getFilesDir().getAbsolutePath()));
        } catch (UnsatisfiedLinkError error) {
            documents.setText("کتابخانهٔ هسته Rust بارگذاری نشده است.");
        }
    }

    private void checkCore() {
        final boolean healthy;
        try {
            healthy = NativeBridge.nativeCoreSelfCheck();
        } catch (LinkageError error) {
            status.setText("کتابخانهٔ بومی هسته بارگذاری نشد.");
            status.setContentDescription("payvand-jni-link-error");
            coreButton.setContentDescription("payvand-jni-link-error");
            Log.e("PayvandG0", "PAYVAND_G0_JNI_LINK_ERROR");
            return;
        }

        if (!healthy) {
            status.setText("آزمایش سلامت هسته Rust ناموفق بود.");
            status.setContentDescription("payvand-jni-failed");
            coreButton.setContentDescription("payvand-jni-failed");
            Log.e("PayvandG0", "PAYVAND_G0_JNI_SELF_CHECK_FAILED");
            return;
        }

        // Record the core/JNI self-check before querying optional local metadata.
        Log.i("PayvandG0", "PAYVAND_G0_JNI_CORE_OK");
        try {
            int identityCount = NativeBridge.nativeIdentityCount(getFilesDir().getAbsolutePath());
            if (identityCount < 0) {
                status.setText("هسته Rust فعال است؛ دفتر هویت فعلاً در دسترس نیست.");
                status.setContentDescription("payvand-jni-registry-unavailable");
                coreButton.setContentDescription("payvand-jni-registry-unavailable");
                Log.e("PayvandG0", "PAYVAND_G0_IDENTITY_REGISTRY_UNAVAILABLE");
            } else {
                status.setText("هسته Rust فعال است؛ تعداد هویت‌های ثبت‌شده: " + identityCount);
                status.setContentDescription("payvand-jni-ok");
                coreButton.setContentDescription("payvand-jni-ok");
                Log.i("PayvandG0", "PAYVAND_G0_JNI_OK");
            }
        } catch (RuntimeException error) {
            status.setText("هسته Rust فعال است؛ خواندن دفتر هویت با خطا روبه‌رو شد.");
            status.setContentDescription("payvand-jni-registry-error");
            coreButton.setContentDescription("payvand-jni-registry-error");
            Log.e("PayvandG0", "PAYVAND_G0_IDENTITY_REGISTRY_EXCEPTION");
        }
    }

    private EditText edit(String hint, boolean singleLine, int minLines) {
        EditText input = new EditText(this);
        input.setSingleLine(singleLine);
        input.setMinLines(minLines);
        input.setHint(hint);
        input.setTextDirection(View.TEXT_DIRECTION_RTL);
        input.setTextAlignment(View.TEXT_ALIGNMENT_VIEW_END);
        input.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        input.setTypeface(persianTypeface);
        input.setTextColor(Color.rgb(238, 244, 240));
        input.setHintTextColor(Color.rgb(141, 154, 146));
        input.setBackgroundTintList(android.content.res.ColorStateList.valueOf(
                Color.rgb(36, 234, 135)));
        return input;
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

    private LinearLayout.LayoutParams fieldLayout() {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        params.topMargin = dp(4);
        params.bottomMargin = dp(8);
        return params;
    }

    private LinearLayout.LayoutParams buttonLayout() {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, dp(54));
        params.topMargin = dp(6);
        params.bottomMargin = dp(4);
        return params;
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

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
