// How the page traces an injection route: which step it lights on an
// existing arrow and which it draws as a delivery line. Pure, so it can be
// tested outside the browser (map-web's tests run it under Node).
const Deliveries = (() => {
  const injecting = (role) => role === "injects" || role === "adapts";

  // The route's steps from one project module to the next, each with the
  // role of its hop. A step whose hop has no injection role takes the
  // route's own: full or adapted. The first step is the wiring, from the
  // supplier into the program; the rest are injections.
  function legsOf(route) {
    const fallback = route.roles.find(injecting) || "injects";
    const legs = [];
    let at = route.origin.module;
    for (const hop of route.hops) {
      const next = hop.to.module;
      if (!next || next === at) continue;
      if (at) legs.push({ from: at, to: next, role: injecting(hop.role) ? hop.role : fallback });
      at = next;
    }
    return legs;
  }

  // The injection steps after the wiring, split into those an arrow already
  // drawn shows (`lit`) and those a delivery line stands in for (`lines`).
  // A step whose role the reader has hidden is left out of both, so hiding
  // a role never brings it back as a line. `hasArrow(from, to, role)` says
  // whether that arrow is drawn.
  function injectionSteps(route, hiddenRoles, hasArrow) {
    const lit = [];
    const lines = [];
    for (const leg of legsOf(route).slice(1)) {
      if (hiddenRoles.has(leg.role)) continue;
      (hasArrow(leg.from, leg.to, leg.role) ? lit : lines).push(leg);
    }
    return { lit, lines };
  }

  return { legsOf, injectionSteps };
})();
if (typeof module !== "undefined") module.exports = Deliveries;
