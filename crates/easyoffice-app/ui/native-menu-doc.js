(function (host) {
  "use strict";

  // Word-processor and shared office native menu actions kept outside `shell-chrome.js`
  // so `shell-chrome.js` stays under the 1,000-line ceiling (`PD-417`).
  const ACTIONS = Object.freeze({
    "file:doc-properties": "studio-cmd:doc-properties",
    "tool:doc-compare": "studio-cmd:doc-compare",
  });

  host.__EASYOFFICE_NATIVE_MENU_DOC__ = Object.freeze({ ACTIONS });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
