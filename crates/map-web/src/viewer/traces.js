// How the page traces an injection route when a module on it is ticked: the
// steps it lights, each on the real arrow of its role. Pure, so it can be
// tested outside the browser (map-web's tests run it under Node).
const Traces = (() => {
  const moving = (role) => role === "wires" || role === "injects" || role === "adapts" || role === "supplies";

  // The role of a step of a route judged `routeRole`, from how the step's
  // hop joins its modules and whether it is the route's first step. The
  // same rule as map-builder's route_roles, so the step has an arrow.
  // Such a step of an adapted injection does not adapt the value: only the
  // hop the evaluator marks adapted does, by its own role.
  function stepRole(routeRole, link, first) {
    const injection = routeRole === "wires" || routeRole === "injects" || routeRole === "adapts";
    if (first && (link === "receiver_uses_sender" || link === "sender_uses_receiver") && injection) return "wires";
    if (link === "sender_uses_receiver" && (routeRole === "injects" || routeRole === "adapts")) return "injects";
    if (link === "sender_uses_receiver" && routeRole === "supplies") return "supplies";
    return null;
  }

  // The route's steps from one project module to the next, sender first,
  // each with the role map-builder gives the step's dependency. A hop's
  // own moving role wins, and only a hop marked adapted is the adapting
  // step. A step into a method's receiver, a call on the value, has no role. Otherwise the route's first moving role decides by the hop's
  // link: for wires or an injection, the first step between modules is
  // wiring whichever side makes the call; later steps where the sender uses
  // the receiver pass the value on unchanged, full injection, or supplied
  // input for a route judged so. Other steps have no role here, so they are
  // not traced.
  function stepsOf(route) {
    const routeRole = route.roles.find(moving) || null;
    const steps = [];
    let first = true;
    route.hops.forEach((hop, index) => {
      const sender = index === 0 ? route.origin.module : route.hops[index - 1].to.module;
      const receiver = hop.to.module;
      // As in map-builder, only a hop along a dependency is a step.
      const alongDependency = hop.link === "receiver_uses_sender" || hop.link === "sender_uses_receiver";
      if (!alongDependency || !sender || !receiver) return;
      // A call the receiver's code makes on the value is use, not a hand-off.
      const role = hop.receiver ? null
        : moving(hop.role) ? hop.role : routeRole && stepRole(routeRole, hop.link, first);
      first = false;
      if (role && sender !== receiver) steps.push({ from: sender, to: receiver, role });
    });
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
