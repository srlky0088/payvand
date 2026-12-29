package org.payvand.app;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.net.Uri;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("payvand_android_bridge");
    }

    private static native int nativeListIdentityCount();

    private static final int BACKGROUND = Color.rgb(6, 8, 7);
    private static final int PRIMARY_TEXT = Color.rgb(238, 244, 240);
    private static final int MUTED_TEXT = Color.rgb(141, 154, 146);
    private static final int ACCENT = Color.rgb(36, 234, 135);
    private static final int REQUEST_OPEN_PDF = 4101;
    private static final int REQUEST_CREATE_PDF = 4102;

    private TextView resultView;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        Window window = getWindow();
        window.setStatusBarColor(BACKGROUND);
        window.setNavigationBarColor(BACKGROUND);
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false);
        }

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setClipToPadding(false);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);
        root.setTextDirection(View.TEXT_DIRECTION_RTL);
        root.setBackgroundColor(BACKGROUND);
        root.setPadding(dp(20), dp(24), dp(20), dp(24));

        TextView title = new TextView(this);
        title.setText("پیوند — رابط بومی اندروید");
        title.setTextColor(PRIMARY_TEXT);
        title.setTextSize(24);
        title.setGravity(Gravity.RIGHT);
        title.setTextDirection(View.TEXT_DIRECTION_RTL);

        TextView description = new TextView(this);
        description.setText("این نمونه با Android Views و یک پوستهٔ نازک Java ساخته شده است. منطق محصول در Rust باقی می‌ماند.");
        description.setTextColor(MUTED_TEXT);
        description.setTextSize(15);
        description.setGravity(Gravity.RIGHT);
        description.setTextDirection(View.TEXT_DIRECTION_RTL);
        LinearLayout.LayoutParams descriptionParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT);
        descriptionParams.topMargin = dp(12);

        EditText input = new EditText(this);
        input.setSingleLine(false);
        input.setMinLines(2);
        input.setHint("برای آزمایش نوشتار فارسی تایپ کنید…");
        input.setTextDirection(View.TEXT_DIRECTION_RTL);
        input.setGravity(Gravity.RIGHT | Gravity.TOP);
        input.setTextColor(PRIMARY_TEXT);
        input.setHintTextColor(MUTED_TEXT);
        LinearLayout.LayoutParams inputParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT);
        inputParams.topMargin = dp(24);

        Button openPdf = new Button(this);
        openPdf.setText("انتخاب PDF با انتخابگر Android");
        openPdf.setAllCaps(false);
        LinearLayout.LayoutParams pickerParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT);
        pickerParams.topMargin = dp(20);

        Button createPdf = new Button(this);
        createPdf.setText("ساخت PDF آزمایشی با Android");
        createPdf.setAllCaps(false);
        LinearLayout.LayoutParams createParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT);
        createParams.topMargin = dp(8);

        Button check = new Button(this);
        check.setText("فراخوانی هسته Rust");
        check.setAllCaps(false);
        LinearLayout.LayoutParams buttonParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT);
        buttonParams.topMargin = dp(16);

        TextView result = new TextView(this);
        result.setText("هنوز Use Case فراخوانی نشده است.");
        result.setTextColor(ACCENT);
        result.setTextSize(14);
        result.setGravity(Gravity.RIGHT);
        result.setTextDirection(View.TEXT_DIRECTION_RTL);
        resultView = result;
        LinearLayout.LayoutParams resultParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT);
        resultParams.topMargin = dp(12);

        openPdf.setOnClickListener(view -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("application/pdf");
            startActivityForResult(intent, REQUEST_OPEN_PDF);
        });

        createPdf.setOnClickListener(view -> {
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("application/pdf");
            intent.putExtra(Intent.EXTRA_TITLE, "payvand-g0-test.pdf");
            startActivityForResult(intent, REQUEST_CREATE_PDF);
        });

        check.setOnClickListener(view -> {
            int count = nativeListIdentityCount();
            if (count < 0) {
                result.setText("فراخوانی هسته Rust ناموفق بود.");
            } else {
                result.setText("Use Case واقعی ListIdentities اجرا شد. تعداد هویت‌ها در Store آزمایشی: " + count);
            }
        });

        root.addView(title);
        root.addView(description, descriptionParams);
        root.addView(input, inputParams);
        root.addView(openPdf, pickerParams);
        root.addView(createPdf, createParams);
        root.addView(check, buttonParams);
        root.addView(result, resultParams);
        scroll.addView(root);
        setContentView(scroll);

        final int left = root.getPaddingLeft();
        final int top = root.getPaddingTop();
        final int right = root.getPaddingRight();
        final int bottom = root.getPaddingBottom();
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            int insetTop;
            int insetBottom;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Insets safe = insets.getInsets(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.ime());
                insetTop = safe.top;
                insetBottom = safe.bottom;
            } else {
                insetTop = insets.getSystemWindowInsetTop();
                insetBottom = insets.getSystemWindowInsetBottom();
            }
            view.setPadding(left, top + insetTop, right, bottom + insetBottom);
            return insets;
        });
        root.requestApplyInsets();
    }


    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            return;
        }

        Uri uri = data.getData();
        try {
            if (requestCode == REQUEST_OPEN_PDF) {
                try (InputStream input = getContentResolver().openInputStream(uri)) {
                    if (input == null) {
                        resultView.setText("خواندن فایل انتخاب‌شده ممکن نشد.");
                        return;
                    }
                    byte[] prefix = new byte[8];
                    int count = input.read(prefix);
                    String marker = count > 0
                            ? new String(prefix, 0, count, StandardCharsets.US_ASCII)
                            : "";
                    resultView.setText(marker.startsWith("%PDF-")
                            ? "PDF از طریق Storage Access Framework انتخاب و خوانده شد."
                            : "فایل انتخاب شد، اما امضای ابتدایی PDF شناسایی نشد.");
                }
            } else if (requestCode == REQUEST_CREATE_PDF) {
                try (OutputStream output = getContentResolver().openOutputStream(uri, "wt")) {
                    if (output == null) {
                        resultView.setText("ایجاد فایل در محل انتخاب‌شده ممکن نشد.");
                        return;
                    }
                    output.write(minimalPdf());
                    output.flush();
                    resultView.setText("PDF آزمایشی از طریق Storage Access Framework ساخته شد.");
                }
            }
        } catch (IOException error) {
            resultView.setText("عملیات فایل ناموفق بود: " + error.getClass().getSimpleName());
        }
    }

    private byte[] minimalPdf() {
        StringBuilder pdf = new StringBuilder("%PDF-1.4\n");
        String content = "BT /F1 14 Tf 20 100 Td (Payvand G0 SAF test) Tj ET";
        String[] objects = new String[] {
                "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
                "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
                "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>\nendobj\n",
                "4 0 obj\n<< /Length " + content.length() + " >>\nstream\n"
                        + content + "\nendstream\nendobj\n",
                "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n"
        };

        int[] offsets = new int[6];
        for (int i = 0; i < objects.length; i++) {
            offsets[i + 1] = pdf.length();
            pdf.append(objects[i]);
        }

        int xref = pdf.length();
        pdf.append("xref\n0 6\n0000000000 65535 f \n");
        for (int i = 1; i < offsets.length; i++) {
            pdf.append(String.format(java.util.Locale.ROOT, "%010d 00000 n \n", offsets[i]));
        }
        pdf.append("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n")
                .append(xref)
                .append("\n%%EOF\n");
        return pdf.toString().getBytes(StandardCharsets.US_ASCII);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
