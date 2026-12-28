# Quran Stream — قارئ ومشغّل القرآن الكريم لسطح المكتب

تطبيق ويندوز خفيف وسريع ومفتوح المصدر للاستماع للقرآن الكريم، قراءة المصحف الشريف، عرض الآيات مع التجويد وكلمات المعاني، ومتابعة أسباب النزول والتفسير — مبني بلغة **Rust** و**egui**.

[![Latest Release](https://img.shields.io/github/v/release/mohamedfouad76672-eng/Quran-Stream?label=Latest%20Release&color=0d9488)](https://github.com/mohamedfouad76672-eng/Quran-Stream/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%2064--bit-blue)](#التحميل-والتشغيل)
[![License](https://img.shields.io/badge/License-MIT-green)](LICENSE)

---

## التحميل والتشغيل

حمّل أحدث إصدار من صفحة **[Releases](https://github.com/mohamedfouad76672-eng/Quran-Stream/releases/latest)**:

- **النسخة المحمولة (`QuranStream-Portable-*-win64.zip`):** فك الضغط وشغّل `quran-stream.exe` مباشرةً بدون تثبيت.
- **المثبّت (`QuranStream-Setup-*.exe`):** تثبيت مباشر مع اختصار على سطح المكتب، مع الاحتفاظ ببياناتك في `%APPDATA%\QuranStream\` عند التحديث.

> **تنبيه Windows SmartScreen:** لأن البرنامج مفتوح المصدر وغير موقّع بشهادة مدفوعة، قد تظهر رسالة حماية من ويندوز في أول تشغيل. اضغط **More info ← Run anyway**. يمكنك التحقق من سلامة الملف عبر ملف `SHA256SUMS.txt` المرفق مع كل إصدار.

---

## أبرز المميزات

- **مكتبة قراء وروايات متعددة:** دمج روايات القارئ الواحد في بطاقة واحدة مع شريط سريع للتبديل بين الروايات.
- **عارض الآيات التفاعلي:**
  - عرض الآية متزامناً مع التلاوة مع تلوين **أحكام التجويد** (لمصحف حفص) و**كلمات المعاني** المتناسقة مع لون الثيم.
  - دعم **5 مصاحف** في عارض الآيات والمصحف: **حفص، ورش، قالون، شعبة، الدوري**، مع تحويل تلقائي لعدّ الآيات عبر جداول `qiraat-ayah-map`.
  - إمكانية تكبير وتصغير خط المعاني من الإعدادات.
- **المصحف الشريف وأسباب النزول:** تصفح كامل للمصحف مع لوحة جانبية عربية لمعلومات السورة وأسباب النزول وتحكم مريح في حجم الخط وتباعد السطور.
- **مشغّل موسّع أنيق:** Audio Visualizer حي ومتفاعل مع الصوت (في المشغّل الموسّع فقط لتوفير موارد الجهاز)، مع إمكانية إضافة صورة مخصصة لأي قارئ من جهازك.
- **التنزيل للاستماع بدون إنترنت:** تنزيل السور مع مؤشر تقدم دائري، والمفضلة، وقوائم التشغيل، وسجل الاستماع، وفحص تلقائي للتحديثات من **الإعدادات ← حول التطبيق**.

---

## البناء من المصدر (Windows)

المتطلبات: **Rust 1.95+** (موصى به) مع toolchain ويندوز.

```powershell
# بناء سريع للتطوير والاختبار (أسرع بـ 3–5 مرات)
cargo build --profile fast-release

# بناء الإصدار النهائي الأصغر حجماً والأعلى أداءً
cargo build --release
```

---

## التواصل والإبلاغ عن المشاكل

- **المشاكل والاقتراحات:** عبر [GitHub Issues](https://github.com/mohamedfouad76672-eng/Quran-Stream/issues)
- **البريد الإلكتروني:** `Qur2nStream@gmail.com`

---

## English Summary

**Quran Stream** is a lightweight, native, open-source Windows Quran streaming and Mushaf desktop app built with **Rust** and **egui**. It supports grouped multi-riwayah reciters, synchronized ayah slide display (with Tajweed & theme-aware word meanings), 5 printed Mushaf editions (Hafs, Warsh, Qalon, Shubah, Douri) with automatic ayah-number mapping, offline downloads, bookmarks, playlists, listening history, Surah info / Asbab al-Nuzul side panel, and built-in GitHub Releases update checking.

Download the latest build from **[Releases](https://github.com/mohamedfouad76672-eng/Quran-Stream/releases/latest)**.

---

## المصادر والشكر

- رسومات صفحات المصاحف والآيات: مشاريع `quran-ws` ومجمع الملك فهد لطباعة المصحف الشريف.
- جداول تحويل عدّ الآيات: `quran-ws/qiraat-ayah-map`.
- أسباب النزول: `mostafaahmed97/asbab-al-nuzul-dataset`.
