// Highlight ```seto blocks with the Python grammar bundled in mdBook (the syntax has the same shape).
(function () {
  function run() {
    if (typeof hljs === 'undefined') return;
    var fn = hljs.highlightElement || hljs.highlightBlock;
    document.querySelectorAll('code.language-seto').forEach(function (el) {
      el.classList.remove('language-seto', 'hljs');
      el.classList.add('language-python');
      el.removeAttribute('data-highlighted');
      fn.call(hljs, el);
      el.classList.add('hljs');
    });
  }
  if (document.readyState === 'complete') run();
  else window.addEventListener('load', run);
})();
