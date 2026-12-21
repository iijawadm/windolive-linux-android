//! The app's words in Arabic. English is written in the code; [`tr`] swaps a
//! whole text, or each of its sentences, for its Arabic when Arabic is on.
//! `{}` in a table entry stands for any text (a shortcut, a version, a name)
//! that is carried over as it is. A sentence with no entry stays English, so
//! a missing line never hides a message.

use std::sync::atomic::{AtomicBool, Ordering};

static ARABIC: AtomicBool = AtomicBool::new(false);

/// The language choices of Settings: (saved value, label).
pub const LANGUAGES: [(&str, &str); 3] = [
    ("auto", "Same as Windows / مثل ويندوز"),
    ("ar", "العربية"),
    ("en", "English"),
];

/// `choice` is Settings' saved value; `windows_arabic` is Windows' display
/// language. True when the app speaks Arabic.
pub fn wants_arabic(choice: Option<&str>, windows_arabic: bool) -> bool {
    match choice {
        Some("ar") => true,
        Some("en") => false,
        _ => windows_arabic,
    }
}

pub fn set_arabic(on: bool) {
    ARABIC.store(on, Ordering::Relaxed);
}

pub fn arabic() -> bool {
    ARABIC.load(Ordering::Relaxed)
}

/// `en` in the app's language.
pub fn tr(en: &str) -> String {
    if arabic() { to_arabic(en) } else { en.to_string() }
}

/// `en` in Arabic, as far as the table goes.
pub fn to_arabic(en: &str) -> String {
    if let Some(ar) = lookup(en.trim()) {
        return ar;
    }
    let mut out = String::new();
    for (piece, sep) in sentences(en) {
        let p = piece.trim();
        if !p.is_empty() {
            out.push_str(&lookup(p).unwrap_or_else(|| p.to_string()));
        }
        out.push_str(sep);
    }
    out.trim_end().to_string()
}

/// `text` cut after each `.`, `?` or `!` followed by a space, and at line
/// breaks: (sentence, what came after it).
fn sentences(text: &str) -> Vec<(&str, &'static str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\n' {
            out.push((&text[start..i], "\n"));
            start = i + 1;
        } else if matches!(b[i], b'.' | b'?' | b'!' | b')') && b.get(i + 1) == Some(&b' ') {
            out.push((&text[start..=i], " "));
            start = i + 2;
            i += 1;
        }
        i += 1;
    }
    if start < text.len() {
        out.push((&text[start..], ""));
    }
    out
}

fn lookup(en: &str) -> Option<String> {
    if let Some((_, v)) = TABLE.iter().find(|(k, _)| *k == en) {
        return Some((*v).to_string());
    }
    for (k, v) in TABLE.iter().filter(|(k, _)| k.contains("{}")) {
        if let Some(parts) = capture(k, en) {
            let mut out = String::new();
            let mut rest = *v;
            for part in parts {
                let Some(at) = rest.find("{}") else { break };
                out.push_str(&rest[..at]);
                out.push_str(part);
                rest = &rest[at + 2..];
            }
            out.push_str(rest);
            return Some(out);
        }
    }
    None
}

/// The texts that `pattern`'s `{}` stand for in `text`, when it matches.
fn capture<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let lits: Vec<&str> = pattern.split("{}").collect();
    let first = lits[0];
    let last = lits[lits.len() - 1];
    if !text.starts_with(first) || !text[first.len()..].ends_with(last) || text.len() < first.len() + last.len() {
        return None;
    }
    let body = &text[first.len()..text.len() - last.len()];
    let mut out = Vec::new();
    let mut rest = body;
    for lit in &lits[1..lits.len() - 1] {
        let at = rest.find(lit)?;
        out.push(&rest[..at]);
        rest = &rest[at + lit.len()..];
    }
    out.push(rest);
    out.iter().all(|s| !s.is_empty() && !s.contains('\n')).then_some(out)
}

const TABLE: &[(&str, &str)] = &[
    (
        "Windows blocks clicks there (admin app, UAC prompt or lock screen). Do that step yourself.",
        "ويندوز يمنع الضغط هنا (برنامج كمسؤول أو نافذة صلاحيات أو شاشة القفل). سوّ هالخطوة بنفسك.",
    ),
    (
        "Windolive's brain was slow to start (slow PC or antivirus scan). Press the shortcut again.",
        "عقل Windolive تأخر في التشغيل (جهاز بطيء أو برنامج حماية يفحصه). اضغط الاختصار مرة ثانية.",
    ),
    (
        "Windows or an antivirus blocked part of Windolive. Allow it in the antivirus or reinstall.",
        "ويندوز أو برنامج الحماية وقّف جزء من Windolive. اسمح له في برنامج الحماية، أو ثبّته من جديد.",
    ),
    (
        "No internet, or the AI company is not answering. Check the connection and try again.",
        "ما فيه إنترنت، أو شركة الذكاء الاصطناعي ما ترد. تأكد من الاتصال وجرب مرة ثانية.",
    ),
    (
        "The AI company refused the key. Check it in Settings (the company and the key).",
        "شركة الذكاء الاصطناعي رفضت المفتاح. راجعه في الإعدادات (الشركة والمفتاح).",
    ),
    (
        "The account behind this key has no credit left. Add credit or use another key in Settings.",
        "الحساب اللي عليه المفتاح خلص رصيده. اشحن رصيد أو حط مفتاح ثاني في الإعدادات.",
    ),
    (
        "Too many requests, or the free daily limit is used up. Try again in a little while.",
        "طلبات كثيرة، أو خلص الحد المجاني اليومي. جرب بعد شوي.",
    ),
    (
        "The AI service is busy right now. Windolive tried its other models; try again in a minute.",
        "خدمة الذكاء الاصطناعي مضغوطة الحين. Windolive جرب موديلاته الثانية؛ جرب بعد دقيقة.",
    ),
    (
        "The model chosen in Settings is not available. Pick another one in Settings.",
        "الموديل المختار في الإعدادات مو متوفر. اختر غيره من الإعدادات.",
    ),
    (
        "Another program is using Windolive's port (8765). Close it or restart the PC, then try again.",
        "فيه برنامج ثاني ماسك منفذ Windolive (8765). سكّره أو أعد تشغيل الجهاز وجرب مرة ثانية.",
    ),
    // Tray menu.
    ("Type a request…", "اكتب طلب…"),
    ("Real control (mouse and keyboard)", "تحكم فعلي (الماوس والكيبورد)"),
    ("Stop watching (save the job)", "وقّف المشاهدة (احفظ المهمة)"),
    ("Teach a job (watch me do it once)…", "علّمه مهمة (شوفني أسويها مرة)…"),
    ("What Windolive remembers…", "وش يتذكر Windolive…"),
    ("Update now to {}", "حدّث الحين إلى {}"),
    ("Update now", "حدّث الحين"),
    (
        "Settings (key, model, shortcut)…",
        "الإعدادات (المفتاح، الموديل، الاختصار)…",
    ),
    ("Open the log", "افتح السجل"),
    ("Quit Windolive", "اقفل Windolive"),
    // Settings window.
    ("Windolive Settings", "إعدادات Windolive"),
    ("AI company:", "شركة الذكاء:"),
    ("Get a key…", "جيب مفتاح…"),
    ("Paste your key:", "الصق مفتاحك:"),
    ("Model:", "الموديل:"),
    ("Talk shortcut:", "اختصار الكلام:"),
    ("How to talk:", "طريقة الكلام:"),
    ("Language:", "اللغة:"),
    ("Save", "حفظ"),
    ("Cancel", "إلغاء"),
    (
        "Let Windolive click and type for me. It asks before risky steps (sending, deleting, paying). Off: it only shows the steps.",
        "خلّ Windolive يضغط ويكتب عني. يسألني قبل الخطوات الحساسة (الإرسال، الحذف، الدفع). لو مقفول: يعرض الخطوات بس.",
    ),
    (
        "Ask me before every Enter or Space, not only before sending, deleting or paying (slower)",
        "اسألني قبل كل Enter أو مسافة، مو بس قبل الإرسال والحذف والدفع (أبطأ)",
    ),
    (
        "Start Windolive when I sign in to Windows",
        "شغّل Windolive لما أدخل ويندوز",
    ),
    (
        "Allow the microphone (turns on Windows' microphone access for desktop apps)",
        "اسمح بالمايك (يشغّل وصول تطبيقات سطح المكتب للمايك في ويندوز)",
    ),
    (
        "Count me anonymously: once a day, download a tiny file from GitHub named after this version, so the project can count versions. Nothing about you or this PC is sent.",
        "احسبني بدون ما تعرفني: مرة في اليوم ينزّل ملف صغير من GitHub اسمه رقم النسخة، عشان نعرف عدد كل نسخة. ما ينرسل أي شي عنك أو عن جهازك.",
    ),
    (
        "Help count how many people use each Windolive version?\n\nOnce a day Windolive would download a tiny file from GitHub named after its version (for example v-1.0.0.txt). GitHub's download count is the whole count. No ID, no name, no keys, nothing from the screen or your files. You can turn it off any time in Settings.",
        "تساعدنا نعرف كم شخص يستخدم كل نسخة من Windolive؟\n\nمرة في اليوم ينزّل Windolive ملف صغير من GitHub اسمه رقم النسخة (مثل v-1.0.0.txt). عدد مرات التنزيل في GitHub هو العدّ كله. لا رقم تعريف ولا اسم ولا مفاتيح ولا شي من الشاشة أو ملفاتك. تقدر تقفله أي وقت من الإعدادات.",
    ),
    (
        "Keys are kept encrypted for your Windows account on this PC, and are only sent to the company they belong to.",
        "المفاتيح محفوظة مشفّرة لحسابك في ويندوز على هذا الجهاز، وما تنرسل إلا للشركة صاحبة المفتاح.",
    ),
    (
        "Live conversation: press once, talk, press again to end",
        "محادثة مباشرة: اضغط مرة، تكلم، واضغط مرة ثانية للإنهاء",
    ),
    (
        "Push to talk: hold the shortcut while you speak",
        "اضغط وتكلم: اضغط الاختصار وأنت تتكلم",
    ),
    // Welcome and key status.
    (
        "Click the Windolive icon and type what you want done.",
        "اضغط أيقونة Windolive واكتب وش تبي.",
    ),
    (
        "Press {} once and just talk: Windolive answers out loud and works on the PC while you watch.",
        "اضغط {} مرة وتكلم بس: Windolive يرد بصوته ويشتغل على الجهاز وأنت تشوف.",
    ),
    ("Press {} again to end.", "اضغط {} مرة ثانية للإنهاء."),
    ("Or click the icon and type.", "أو اضغط الأيقونة واكتب."),
    (
        "Hold {}, say what you want done, then let go.",
        "اضغط {} مع الاستمرار، قل وش تبي، وبعدين اتركه.",
    ),
    ("Or click the icon and type it.", "أو اضغط الأيقونة واكتبه."),
    (
        "Windolive runs next to the clock (no window).",
        "Windolive يشتغل جنب الساعة (بدون نافذة).",
    ),
    (
        "If you do not see its icon, click the ^ arrow there.",
        "إذا ما شفت أيقونته، اضغط السهم ^ هناك.",
    ),
    (
        "Press Esc twice to stop a task at any time.",
        "اضغط Esc مرتين عشان توقف أي مهمة بأي وقت.",
    ),
    ("A key is saved.", "فيه مفتاح محفوظ."),
    ("Paste a new one to replace it.", "الصق مفتاح جديد عشان تبدله."),
    (
        "Using the key from your Windows environment (setx).",
        "يستخدم المفتاح من متغيرات ويندوز (setx).",
    ),
    ("Paste one here to replace it.", "الصق واحد هنا عشان تبدله."),
    ("No key yet.", "ما فيه مفتاح للحين."),
    (
        "Click Get a key, copy it, and paste it above.",
        "اضغط جيب مفتاح، انسخه، والصقه فوق.",
    ),
    ("Voice is ready.", "الصوت جاهز."),
    ("This key also turns on voice.", "هذا المفتاح يشغّل الصوت بعد."),
    (
        "This key is all you need: voice runs on this PC.",
        "هذا المفتاح يكفي: الصوت يشتغل على جهازك.",
    ),
    ("Voice runs on this PC.", "الصوت يشتغل على جهازك."),
    (
        "(A free Gemini key adds live two-way conversation.)",
        "(مفتاح Gemini المجاني يضيف محادثة مباشرة.)",
    ),
    (
        "This key does not look like a {} key. Check that you picked the right company.",
        "هذا المفتاح ما يشبه مفاتيح {}. تأكد إنك اخترت الشركة الصح.",
    ),
    // Saving.
    ("Saved.", "تم الحفظ."),
    (
        "Windolive still needs a key: open Settings from its icon.",
        "Windolive يحتاج مفتاح: افتح الإعدادات من أيقونته.",
    ),
    (
        "Click the Windolive icon next to the clock and type a request.",
        "اضغط أيقونة Windolive جنب الساعة واكتب طلبك.",
    ),
    ("Press {} once and talk to me.", "اضغط {} مرة وكلمني."),
    ("Press it again to end.", "اضغطه مرة ثانية للإنهاء."),
    (
        "Press {}, talk, then press it again.",
        "اضغط {}، تكلم، وبعدين اضغطه مرة ثانية.",
    ),
    ("Could not save: {}", "ما قدرت أحفظ: {}"),
    ("The microphone is on.", "المايك اشتغل."),
    (
        "Windows still blocks the microphone for the whole PC. Turn it on in the Settings page that just opened.",
        "ويندوز مانع المايك للجهاز كامل. شغّله من صفحة الإعدادات اللي انفتحت الحين.",
    ),
    ("Save it anyway?", "تحفظه على كل حال؟"),
    ("That does not look like a {} key.", "هذا ما يشبه مفتاح {}."),
    (
        "Copy the whole key (a long line of letters and numbers, no spaces) and paste it again.",
        "انسخ المفتاح كامل (سطر طويل من حروف وأرقام بدون مسافات) والصقه مرة ثانية.",
    ),
    ("{} is taken by another program.", "{} مستخدم في برنامج ثاني."),
    ("Windolive uses {} instead.", "Windolive بيستخدم {} بداله."),
    // Tray tips and the bar.
    ("Windolive is ready", "Windolive جاهز"),
    ("Windolive: click to type a request", "Windolive: اضغط عشان تكتب طلب"),
    (
        "Windolive: hold {} and speak, or click to type",
        "Windolive: اضغط {} وتكلم، أو اضغط عشان تكتب",
    ),
    ("Windolive: what should I do?", "Windolive: وش أسوي؟"),
    (
        "Click this icon and type what you want done.",
        "اضغط هالأيقونة واكتب وش تبي.",
    ),
    (
        "Hold {} and say what you want done, or click this icon and type it.",
        "اضغط {} وقل وش تبي، أو اضغط هالأيقونة واكتبه.",
    ),
    ("Esc twice stops a task.", "Esc مرتين يوقف المهمة."),
    ("Listening", "أسمعك"),
    ("Listening…", "أسمعك…"),
    (
        "Listening… press the shortcut again when you are done (or hold it while you talk).",
        "أسمعك… اضغط الاختصار مرة ثانية لما تخلص (أو اضغطه مع الاستمرار وأنت تتكلم).",
    ),
    (
        "Listening… press the shortcut again when you are done.",
        "أسمعك… اضغط الاختصار مرة ثانية لما تخلص.",
    ),
    ("No speech heard", "ما سمعت كلام"),
    (
        "No speech heard. Is the mic on? (Windows Settings > Privacy > Microphone)",
        "ما سمعت كلام. المايك شغّال؟ (إعدادات ويندوز > الخصوصية > الميكروفون)",
    ),
    ("I did not catch that.", "ما فهمت."),
    (
        "Press the shortcut, talk, then press it again.",
        "اضغط الاختصار، تكلم، وبعدين اضغطه مرة ثانية.",
    ),
    ("Working on: {}", "أشتغل على: {}"),
    ("You: {}", "أنت: {}"),
    (
        "Done (preview: nothing was clicked or typed)",
        "خلصت (معاينة: ما ضغطت ولا كتبت شي)",
    ),
    ("Something went wrong", "صار خطأ"),
    ("Starting…", "يشتغل…"),
    ("Still working on the last task.", "للحين أشتغل على المهمة اللي قبل."),
    ("Press Esc twice to stop it.", "اضغط Esc مرتين عشان توقفها."),
    (
        "Stopping the task, then quitting…",
        "أوقف المهمة، وبعدين أقفل البرنامج…",
    ),
    ("Connecting the live conversation…", "أوصّل المحادثة المباشرة…"),
    ("Live: I'm listening.", "مباشر: أسمعك."),
    (
        "Preview only: real control is off, so I only show the steps.",
        "معاينة فقط: التحكم الحقيقي مقفل، فأنا بس أوريك الخطوات.",
    ),
    (
        "Right-click the icon by the clock and choose Real control to let me click and type.",
        "اضغط بالزر الأيمن على الأيقونة جنب الساعة واختر Real control عشان أضغط وأكتب بنفسي.",
    ),
    ("Talk to me.", "كلمني."),
    ("({} or Esc twice to end)", "({} أو Esc مرتين للإنهاء)"),
    ("Ending the conversation…", "أنهي المحادثة…"),
    ("Conversation ended", "انتهت المحادثة"),
    ("Live mode stopped", "توقف الوضع المباشر"),
    ("No microphone", "ما فيه مايك"),
    (
        "Starting the Windolive brain (the first start can take a minute)…",
        "أشغّل عقل Windolive (أول مرة ممكن تاخذ دقيقة)…",
    ),
    (
        "Real control is on: Windolive clicks and types.",
        "التحكم الفعلي شغّال: Windolive يضغط ويكتب.",
    ),
    ("Esc twice stops it.", "Esc مرتين يوقفه."),
    (
        "Preview only: Windolive shows each step and does nothing.",
        "معاينة بس: Windolive يعرض كل خطوة وما يسوي شي.",
    ),
    (
        "First choose in Settings, then hold the keys again and speak.",
        "اختر من الإعدادات أول، وبعدين اضغط الاختصار وتكلم.",
    ),
    (
        "First choose in Settings, then press the keys again.",
        "اختر من الإعدادات أول، وبعدين اضغط الاختصار مرة ثانية.",
    ),
    // Voice and microphone.
    (
        "Getting voice ready on this PC. You can type meanwhile: click the icon by the clock.",
        "أجهّز الصوت على جهازك. تقدر تكتب إلى ذاك الوقت: اضغط الأيقونة جنب الساعة.",
    ),
    (
        "Voice is ready. Press the shortcut, talk, and press it again to send.",
        "الصوت جاهز. اضغط الاختصار، تكلم، واضغطه مرة ثانية عشان ترسل.",
    ),
    (
        "The voice download did not finish (check the internet). It tries again the next time you press the shortcut. You can type meanwhile.",
        "تجهيز الصوت ما كمل. يحاول مرة ثانية لما تضغط الاختصار. تقدر تكتب إلى ذاك الوقت.",
    ),
    (
        "To talk out loud, add a free Gemini key in Settings (Google Gemini, Get a key). For now, click the icon by the clock and type.",
        "عشان تتكلم بصوتك، أضف مفتاح Gemini مجاني من الإعدادات (Google Gemini، جيب مفتاح). الحين اضغط الأيقونة جنب الساعة واكتب.",
    ),
    ("Windows is blocking the microphone.", "ويندوز مانع المايك."),
    (
        "In the Settings page that just opened, turn on Microphone access and Let desktop apps access your microphone, then press the shortcut again.",
        "في صفحة الإعدادات اللي انفتحت، شغّل الوصول إلى الميكروفون والسماح لتطبيقات سطح المكتب، وبعدين اضغط الاختصار مرة ثانية.",
    ),
    (
        "Or click the Windolive icon and type.",
        "أو اضغط أيقونة Windolive واكتب.",
    ),
    (
        "Windolive hears only silence from the microphone.",
        "Windolive ما يسمع من المايك إلا صمت.",
    ),
    (
        "In the Settings page that just opened, check that desktop apps may use the microphone, and that the right microphone is the default and not muted.",
        "في صفحة الإعدادات اللي انفتحت، تأكد إن تطبيقات سطح المكتب مسموح لها بالمايك، وإن المايك الصح هو الافتراضي ومو مكتوم.",
    ),
    (
        "No microphone found. Plug one in (or turn it on in Windows sound settings), or click the Windolive icon and type.",
        "ما لقيت مايك. وصّل واحد (أو شغّله من إعدادات الصوت في ويندوز)، أو اضغط أيقونة Windolive واكتب.",
    ),
    (
        "The microphone is busy in another app (a call or a recorder). Close it and try again, or click the Windolive icon and type.",
        "المايك مشغول في برنامج ثاني (مكالمة أو مسجّل). اقفله وجرب مرة ثانية، أو اضغط أيقونة Windolive واكتب.",
    ),
    (
        "The microphone did not open (Windows code {}). Check it in Windows sound settings, or click the Windolive icon and type.",
        "المايك ما انفتح (رمز ويندوز {}). شيّك عليه في إعدادات الصوت، أو اضغط أيقونة Windolive واكتب.",
    ),
    ("The microphone did not start.", "المايك ما اشتغل."),
    (
        "Your key works: it does the thinking and the clicking.",
        "مفتاحك شغّال: يفكّر ويضغط.",
    ),
    (
        "To talk out loud, also add a free Gemini key: in AI company pick Google Gemini, click Get a key, paste it, Save.",
        "عشان تتكلم بصوتك، أضف مفتاح Gemini مجاني: في شركة الذكاء اختر Google Gemini، اضغط جيب مفتاح، الصقه، واحفظ.",
    ),
    (
        "Until then, click the Windolive icon next to the clock and type what you want.",
        "إلى ذاك الوقت، اضغط أيقونة Windolive جنب الساعة واكتب وش تبي.",
    ),
    // Teaching.
    ("Already watching.", "أشوفك من قبل."),
    (
        "Name the job you will show me (e.g. weekly ads report), then press Enter.",
        "سمّ المهمة اللي بتوريني ياها (مثلاً تقرير الإعلانات الأسبوعي)، وبعدين اضغط Enter.",
    ),
    ("Nothing to teach without a name.", "لازم تسمّي المهمة."),
    ("Watching: do the job now.", "أشوفك: سوّ المهمة الحين."),
    ("Press Esc twice when you are done.", "اضغط Esc مرتين لما تخلص."),
    ("Watching: {} steps so far.", "أشوفك: {} خطوات للحين."),
    ("Esc twice when done.", "Esc مرتين لما تخلص."),
    (
        "I did not see any clicks or typing, so nothing was saved.",
        "ما شفت أي ضغط أو كتابة، فما حفظت شي.",
    ),
    ("Not saved.", "ما انحفظ."),
    (
        "Could not watch the keyboard and mouse.",
        "ما قدرت أراقب الكيبورد والماوس.",
    ),
    // Confirmations and updates.
    ("Windolive wants to: {}", "Windolive يبي: {}"),
    ("Allow this step?", "تسمح بهالخطوة؟"),
    ("Updated to Windolive {}.", "تحدّث إلى Windolive {}."),
    ("Windolive {} is ready.", "Windolive {} جاهز."),
    (
        "Right-click the icon and choose Update now.",
        "كلك يمين على الأيقونة واختر حدّث الحين.",
    ),
    ("The update could not start: {}", "التحديث ما بدأ: {}"),
    ("Check for updates now", "افحص عن تحديث الحين"),
    ("Checking for updates.", "أفحص عن تحديثات."),
    (
        "A new version is downloaded and checked before it is offered, which can take a few minutes.",
        "النسخة الجديدة تتنزّل وتتفحص قبل ما أعرضها عليك، وهذا ممكن ياخذ كم دقيقة.",
    ),
    ("Windolive is up to date ({}).", "عندك آخر نسخة من Windolive ({})."),
    ("Could not check for updates: {}", "ما قدرت أفحص عن تحديثات: {}"),
    (
        "Update checks are off on this PC (WINDOLIVE_NO_UPDATE=1).",
        "فحص التحديثات مطفّى على هالجهاز (WINDOLIVE_NO_UPDATE=1).",
    ),
    (
        "This copy of Windolive cannot check for updates.",
        "هالنسخة من Windolive ما تقدر تفحص عن تحديثات.",
    ),
    (
        "Download new versions from the releases page.",
        "نزّل النسخ الجديدة من صفحة الإصدارات.",
    ),
    (
        "Windolive {} did not start on this PC before, so it is not offered again.",
        "Windolive {} ما اشتغل على هالجهاز قبل، فما راح أعرضه مرة ثانية.",
    ),
    ("Wait for the next version.", "انتظر النسخة اللي بعدها."),
    (
        "The downloaded update to {} changed after it was checked, so it was not installed and will be downloaded again. You are still on {}.",
        "ملف التحديث إلى {} تغيّر بعد ما انفحص، فما ثبّته وراح يتنزّل من جديد. أنت للحين على {}.",
    ),
    (
        "The update to {} did not install (code {}); you are still on {}.",
        "التحديث إلى {} ما تثبّت (رمز {})؛ أنت للحين على {}.",
    ),
    (
        "Windolive {} did not start, so it went back to {} on its own.",
        "Windolive {} ما اشتغل، فرجع لحاله إلى {}.",
    ),
    ("It will not be offered again.", "وما راح ينعرض مرة ثانية."),
    (
        "Windolive {} did not start and going back to {} failed (code {}).",
        "Windolive {} ما اشتغل، والرجوع إلى {} فشل (رمز {}).",
    ),
    ("Reinstall it from the releases page.", "ثبّته من جديد من صفحة الإصدارات."),
    ("Windolive cannot start: {}", "Windolive ما يقدر يشتغل: {}"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_texts_sentences_and_placeholders() {
        assert_eq!(to_arabic("Open the log"), "افتح السجل");
        assert_eq!(to_arabic("Update now to 0.9.3"), "حدّث الحين إلى 0.9.3");
        assert_eq!(
            to_arabic("Saved. Press Ctrl+Space, talk, then press it again. Voice runs on this PC."),
            "تم الحفظ. اضغط Ctrl+Space، تكلم، وبعدين اضغطه مرة ثانية. الصوت يشتغل على جهازك."
        );
        assert_eq!(
            to_arabic("Windolive wants to: send the mail\n\nAllow this step?"),
            "Windolive يبي: send the mail\n\nتسمح بهالخطوة؟"
        );
        // Unknown sentences stay as they are.
        assert_eq!(
            to_arabic("Brand new words. Voice is ready."),
            "Brand new words. الصوت جاهز."
        );
    }

    #[test]
    fn update_messages_in_arabic() {
        // Every message the update thread and the updater can show.
        let cases = [
            ("Check for updates now", "افحص عن تحديث الحين"),
            (
                "Windolive 1.0.0 is ready. Right-click the icon and choose Update now.",
                "Windolive 1.0.0 جاهز. كلك يمين على الأيقونة واختر حدّث الحين.",
            ),
            (
                "Windolive is up to date (0.9.3).",
                "عندك آخر نسخة من Windolive (0.9.3).",
            ),
            (
                "Could not check for updates: GitHub did not answer within 10 seconds.",
                "ما قدرت أفحص عن تحديثات: GitHub did not answer within 10 seconds.",
            ),
            (
                "Windolive 1.0.0 did not start, so it went back to 0.9.3 on its own. It will not be offered again.",
                "Windolive 1.0.0 ما اشتغل، فرجع لحاله إلى 0.9.3. وما راح ينعرض مرة ثانية.",
            ),
            (
                "The update to 1.0.0 did not install (code 1603); you are still on 0.9.3.",
                "التحديث إلى 1.0.0 ما تثبّت (رمز 1603)؛ أنت للحين على 0.9.3.",
            ),
            (
                "Windolive 1.0.0 did not start and going back to 0.9.3 failed (code -2). Reinstall it from the releases page.",
                "Windolive 1.0.0 ما اشتغل، والرجوع إلى 0.9.3 فشل (رمز -2). ثبّته من جديد من صفحة الإصدارات.",
            ),
            (
                "The downloaded update to 1.0.0 changed after it was checked, so it was not installed and will be downloaded again. You are still on 0.9.3.",
                "ملف التحديث إلى 1.0.0 تغيّر بعد ما انفحص، فما ثبّته وراح يتنزّل من جديد. أنت للحين على 0.9.3.",
            ),
            ("Updated to Windolive 1.0.0.", "تحدّث إلى Windolive 1.0.0."),
        ];
        for (en, ar) in cases {
            assert_eq!(to_arabic(en), ar, "{en}");
        }
    }

    #[test]
    fn every_entry_placeholder_count_matches() {
        for (en, ar) in TABLE {
            assert_eq!(en.matches("{}").count(), ar.matches("{}").count(), "{en}");
        }
    }

    #[test]
    fn the_count_consent_is_in_arabic_whole() {
        for en in [crate::app::COUNT_CHECK, crate::app::COUNT_QUESTION] {
            let ar = to_arabic(en);
            assert!(lookup(en).is_some(), "a whole entry, not pieces: {en}");
            assert!(!ar.contains("named after"), "{ar}");
            assert!(ar.contains("رقم النسخة"), "says what is sent: {ar}");
        }
    }

    #[test]
    fn language_choice() {
        assert!(wants_arabic(None, true));
        assert!(wants_arabic(Some("auto"), true));
        assert!(!wants_arabic(Some("en"), true));
        assert!(wants_arabic(Some("ar"), false));
    }

    #[test]
    fn english_is_untouched_when_off() {
        set_arabic(false);
        assert_eq!(tr("Open the log"), "Open the log");
    }
}
