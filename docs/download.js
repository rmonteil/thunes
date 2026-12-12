// Points the download buttons at the files of the latest GitHub release and
// highlights the visitor's operating system. Without JavaScript, or if the
// GitHub API is unreachable, the buttons keep linking to the releases page.
(function () {
  "use strict";

  var REPO = "rmonteil/thunes";
  var PATTERNS = {
    deb: /_amd64\.deb$/,
    dmg: /_universal\.dmg$/,
    exe: /_x64-setup\.exe$/,
    apk: /_android\.apk$/
  };
  var OS_LABEL = { linux: "Ubuntu", mac: "Mac", windows: "Windows", android: "Android" };

  function detectOs() {
    var ua = navigator.userAgent || "";
    var platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    if (/android/i.test(ua)) return "android";
    if (/iphone|ipad|ipod/i.test(ua)) return null;
    if (/win/i.test(platform) || /windows/i.test(ua)) return "windows";
    if (/mac/i.test(platform) || /mac os x/i.test(ua)) return "mac";
    if (/linux/i.test(platform) || /linux/i.test(ua)) return "linux";
    return null;
  }

  var os = detectOs();
  var hero = document.getElementById("hero-download");

  if (os) {
    var card = document.querySelector('.dl[data-os="' + os + '"]');
    if (card) card.classList.add("mine");
    if (hero) hero.textContent = "Télécharger pour " + OS_LABEL[os];
  }

  fetch("https://api.github.com/repos/" + REPO + "/releases/latest", {
    headers: { Accept: "application/vnd.github+json" }
  })
    .then(function (r) { return r.ok ? r.json() : Promise.reject(r.status); })
    .then(function (release) {
      var urls = {};
      (release.assets || []).forEach(function (a) {
        Object.keys(PATTERNS).forEach(function (key) {
          if (PATTERNS[key].test(a.name)) urls[key] = a.browser_download_url;
        });
      });
      document.querySelectorAll("[data-asset]").forEach(function (btn) {
        var url = urls[btn.getAttribute("data-asset")];
        if (url) btn.href = url;
      });
      // Versions published before the Android app: say it is coming.
      if (!urls.apk) {
        var pending = document.getElementById("apk-pending");
        if (pending) pending.hidden = false;
      }
      var label = document.getElementById("version-label");
      if (label && release.tag_name) {
        label.textContent = "Version " + release.tag_name.replace(/^v/, "");
      }
    })
    .catch(function () { /* keep the releases page links */ });
})();
