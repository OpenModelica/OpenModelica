// name: FuncViaComp8
// keywords:
// status: correct
//
// Checks that a function called via an outer component whose inner is
// generated (no inner declared) gets its default arguments from the
// generated inner, like world.gravityAcceleration in MSL MultiBody. The
// function can also be in a component of the outer component.
//

function gravityTypes
  input Real r;
  input Real g0;
  input Real n0;
  output Real a = -g0 * r * n0;
end gravityTypes;

model Field
  parameter Real b = 3;
  function strength = gravityTypes(g0 = b, n0 = 1);
end Field;

model World
  parameter Real g = 9.81;
  parameter Real n = 2;
  function gravity = gravityTypes(g0 = g, n0 = n);
  Field field;
end World;

model Fixed
  outer World world;
  Real a = world.gravity(time);
  Real b = world.field.strength(time);
end Fixed;

model FuncViaComp8
  Fixed fixed;
  Fixed fixedArray[2];
end FuncViaComp8;

// Result:
// function FuncViaComp8.fixed.world.field.strength
//   input Real r;
//   input Real g0 = 3.0;
//   input Real n0 = 1.0;
//   output Real a = -g0 * r * n0;
// end FuncViaComp8.fixed.world.field.strength;
//
// function FuncViaComp8.fixed.world.gravity
//   input Real r;
//   input Real g0 = 9.81;
//   input Real n0 = 2.0;
//   output Real a = -g0 * r * n0;
// end FuncViaComp8.fixed.world.gravity;
//
// class FuncViaComp8
//   Real fixed.a = FuncViaComp8.fixed.world.gravity(time, world.g, world.n);
//   Real fixed.b = FuncViaComp8.fixed.world.field.strength(time, world.field.b, 1.0);
//   Real fixedArray[1].a = FuncViaComp8.fixed.world.gravity(time, world.g, world.n);
//   Real fixedArray[1].b = FuncViaComp8.fixed.world.field.strength(time, world.field.b, 1.0);
//   Real fixedArray[2].a = FuncViaComp8.fixed.world.gravity(time, world.g, world.n);
//   Real fixedArray[2].b = FuncViaComp8.fixed.world.field.strength(time, world.field.b, 1.0);
//   parameter Real world.g = 9.81;
//   parameter Real world.n = 2.0;
//   parameter Real world.field.b = 3.0;
// end FuncViaComp8;
// [flattening/modelica/scodeinst/FuncViaComp8.mo:31:3-31:20:writable] Warning: An inner declaration for outer component world could not be found and was automatically generated.
//
// endResult
