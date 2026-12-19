(function () {
  var REPO = "mustafabushra/WINDOLIVE";
  var root = document.documentElement;

  // Language: Arabic first, remembered per visitor, ?lang=en works too.
  function setLang(l) {
    root.lang = l;
    root.dir = l === "ar" ? "rtl" : "ltr";
    try { localStorage.setItem("wl-lang", l); } catch (e) {}
  }
  var q = new URLSearchParams(location.search).get("lang");
  var saved = null;
  try { saved = localStorage.getItem("wl-lang"); } catch (e) {}
  setLang(q === "en" || q === "ar" ? q : saved || "ar");
  document.getElementById("lang").addEventListener("click", function () {
    setLang(root.lang === "ar" ? "en" : "ar");
  });

  // Live star count and latest version from GitHub's public API.
  fetch("https://api.github.com/repos/" + REPO)
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (d) {
      // A tiny number reads worse than none, so the count shows from 10 stars.
      if (!d || typeof d.stargazers_count !== "number" || d.stargazers_count < 10) return;
      document.querySelectorAll(".stars").forEach(function (el) {
        el.textContent = d.stargazers_count.toLocaleString("en");
      });
    }).catch(function () {});
  fetch("https://api.github.com/repos/" + REPO + "/releases/latest")
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (d) {
      if (!d || !d.tag_name) return;
      var hasMsi = (d.assets || []).some(function (a) { return a.name === "Windolive-windows-x64.msi"; });
      document.querySelectorAll(".ver").forEach(function (el) {
        el.textContent = d.tag_name + " · MSI";
      });
      // While a fresh release is still building its MSI, send people to the releases page.
      if (!hasMsi) {
        document.querySelectorAll('a[href$="Windolive-windows-x64.msi"]').forEach(function (a) {
          a.href = "https://github.com/" + REPO + "/releases";
        });
      }
    }).catch(function () {});

  // Hero demo: the Live bar's real states while the pointer glides.
  var bar = document.getElementById("livebar");
  var txt = bar.querySelector(".ltext");
  var ptr = document.getElementById("pointer");
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  var script = [
    { t: "Live: I'm listening. Talk to me. (Ctrl+Space or Esc twice to end)", c: "", p: [30, 62] },
    { t: "افتح كروم ودوّر لي تذاكر من جدة إلى تبوك", c: "rtl", p: [30, 62] },
    { t: "Opening Chrome…", c: "work", p: [58, 30] },
    { t: "Typing the search…", c: "work", p: [44, 42], click: true },
    { t: "Pressing Enter, then checking the page…", c: "work", p: [70, 46] },
    { t: "Done", c: "done", p: [52, 70], click: true }
  ];
  var i = 0;
  function step() {
    var s = script[i];
    txt.style.opacity = 0;
    setTimeout(function () {
      txt.textContent = s.t;
      bar.className = "livebar " + s.c;
      txt.style.opacity = 1;
    }, 250);
    ptr.style.left = s.p[0] + "%";
    ptr.style.top = s.p[1] + "%";
    if (s.click) {
      setTimeout(function () {
        ptr.classList.remove("click"); void ptr.offsetWidth; ptr.classList.add("click");
      }, 1150);
    }
    i = (i + 1) % script.length;
    setTimeout(step, i === 0 ? 3200 : 2300);
  }
  setTimeout(step, 1200);
})();
