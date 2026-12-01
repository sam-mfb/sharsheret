// How the page traces an injection route when a module on it is ticked: the
// steps it lights, each on the real arrow of its role. Pure, so it can be
// tested outside the browser (map-web's tests run it under Node).
const Traces = (() => {
  const moving = (role) => role === "wires" || role === "injects" || role === "adapts" || role === "supplies";
  const injecting = (role) => role === "injects" || role === "adapts";

  // The route's steps from one project module to the next, sender first,
  // each with its role. A hop's own moving role wins. Otherwise the first
  // step, from the supplier into the program, is wiring, and each later
  // step takes the route's injection: full or adapted. map-builder gives
  // each step's dependency the same role, so each has an arrow.
  function stepsOf(route) {
    const injection = route.roles.find(injecting) || "injects";
    const steps = [];
    let at = route.origin.module;
    for (const hop of route.hops) {
      const next = hop.to.module;
      if (!next || next === at) continue;
      if (at) {
        const role = moving(hop.role) ? hop.role : steps.length ? injection : "wires";
        steps.push({ from: at, to: next, role });
      }
      at = next;
    }
    return steps;
  }

  // The steps the page lights for a ticked route: every step except those
  // whose role the reader has hidden. Nothing stands in for a hidden or
  // missing arrow.
  function shownSteps(route, hiddenRoles) {
    return stepsOf(route).filter((step) => !hiddenRoles.has(step.role));
  }

  // Whether `arrow` (one of the page's drawn arrows, with `tail`, `head`
  // and `roles`) is the arrow of `step`. Every moving role's arrow is drawn
  // the way the implementation or value moves, from the step's sender to its
  // receiver, so the ends must match in that order; an arrow the other way
  // between the same modules is another step.
  function isArrowOf(step, arrow) {
    return arrow.tail === step.from && arrow.head === step.to && arrow.roles.includes(step.role);
  }

  return { stepsOf, shownSteps, isArrowOf };
})();
if (typeof module !== "undefined") module.exports = Traces;
