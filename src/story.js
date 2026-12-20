for (const i of document.querySelectorAll('.two input')) {
  const set = () => i.parentElement.style.setProperty('--at', i.value + '%');
  i.addEventListener('input', set);
  set();
}
// Clips run only while they are on screen, and not at all if motion is unwanted.
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
const seen = new IntersectionObserver((l) => l.forEach((e) => (e.isIntersecting && !still ? e.target.play().catch(() => {}) : e.target.pause())));
document.querySelectorAll('video').forEach((v) => seen.observe(v));
