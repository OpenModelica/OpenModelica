// name: EvaluateRecord1
// keywords: Evaluate record parameter
// status: correct
//
// Checks that Evaluate=true on a record parameter also applies to the fields
// of the record, and to the fields of the record it is bound to. A field that
// depends on a parameter with Evaluate=false is not evaluated. The fields
// without Evaluate=true keep their bindings. A record with a field that is not
// fixed is not evaluated.
//

model EvaluateRecord1
  record Data
    Real a;
    Boolean b;
  end Data;

  record Definition
    Data data;
    Boolean s;
    Real x;
  end Definition;

  function makeDefinition
    input Real x;
    input Boolean s = false;
    output Definition d = Definition(Data(2*x, false), s, x);
  end makeDefinition;

  constant Definition c = makeDefinition(1);

  model Substance
    parameter Definition definition annotation(Evaluate = true);
    Boolean e = time > 1;
    Real y;
    Real z;
  equation
    if definition.s or e then
      y^3 + y = time;
    else
      y = time;
    end if;
    z = if definition.data.b or e then 1 else definition.data.a;
  end Substance;

  Substance constantBinding(definition = c);
  parameter Definition p = c;
  Substance parameterBinding(definition = p);
  parameter Real k = 3 annotation(Evaluate = false);
  parameter Definition q(data(a = k, b = false), s = false, x = 1);
  Substance partlyEvaluated(definition = q);
  parameter Definition notEvaluated = c;

  record Cell
    parameter Integer n = 1 annotation(Evaluate = true);
    parameter Real rc[n] = {0};
  end Cell;

  parameter Cell cell;
  parameter Cell cells[2] = {cell for i in 1:2};
  Real w = if notEvaluated.s or time > 1 then 1 else 2;

  record Pair
    constant Integer n = 2;
    Real a;
    Real b = 1;
  end Pair;

  function sumPair
    input Pair r;
    output Real y = r.n*(r.a + r.b);
  end sumPair;

  parameter Pair fixedPair(a = 3);
  parameter Real fixedSum = sumPair(fixedPair) annotation(Evaluate = true);
  parameter Pair notFixedPair(a(fixed = false));
  parameter Real notFixedSum = sumPair(notFixedPair) annotation(Evaluate = true);
initial equation
  notFixedPair.a = 2*k;
end EvaluateRecord1;

// Result:
// function EvaluateRecord1.Pair "Automatically generated record constructor for EvaluateRecord1.Pair"
//   input Integer n = 2;
//   input Real a;
//   input Real b = 1.0;
//   output Pair res;
// end EvaluateRecord1.Pair;
//
// function EvaluateRecord1.sumPair
//   input EvaluateRecord1.Pair r;
//   output Real y = /*Real*/(r.n) * (r.a + r.b);
// end EvaluateRecord1.sumPair;
//
// class EvaluateRecord1
//   constant Real c.data.a = 2.0;
//   constant Boolean c.data.b = false;
//   constant Boolean c.s = false;
//   constant Real c.x = 1.0;
//   final parameter Real constantBinding.definition.data.a = 2.0;
//   final parameter Boolean constantBinding.definition.data.b = false;
//   final parameter Boolean constantBinding.definition.s = false;
//   final parameter Real constantBinding.definition.x = 1.0;
//   Boolean constantBinding.e = time > 1.0;
//   Real constantBinding.y;
//   Real constantBinding.z;
//   final parameter Real p.data.a = 2.0;
//   final parameter Boolean p.data.b = false;
//   final parameter Boolean p.s = false;
//   final parameter Real p.x = 1.0;
//   final parameter Real parameterBinding.definition.data.a = 2.0;
//   final parameter Boolean parameterBinding.definition.data.b = false;
//   final parameter Boolean parameterBinding.definition.s = false;
//   final parameter Real parameterBinding.definition.x = 1.0;
//   Boolean parameterBinding.e = time > 1.0;
//   Real parameterBinding.y;
//   Real parameterBinding.z;
//   parameter Real k = 3.0;
//   parameter Real q.data.a = k;
//   final parameter Boolean q.data.b = false;
//   final parameter Boolean q.s = false;
//   final parameter Real q.x = 1.0;
//   parameter Real partlyEvaluated.definition.data.a = q.data.a;
//   final parameter Boolean partlyEvaluated.definition.data.b = false;
//   final parameter Boolean partlyEvaluated.definition.s = false;
//   final parameter Real partlyEvaluated.definition.x = 1.0;
//   Boolean partlyEvaluated.e = time > 1.0;
//   Real partlyEvaluated.y;
//   Real partlyEvaluated.z;
//   parameter Real notEvaluated.data.a = 2.0;
//   parameter Boolean notEvaluated.data.b = false;
//   parameter Boolean notEvaluated.s = false;
//   parameter Real notEvaluated.x = 1.0;
//   final parameter Integer cell.n = 1;
//   parameter Real cell.rc[1] = 0.0;
//   final parameter Integer cells[1].n = 1;
//   parameter Real cells[1].rc[1] = cell.rc[1];
//   final parameter Integer cells[2].n = 1;
//   parameter Real cells[2].rc[1] = cell.rc[1];
//   Real w = if notEvaluated.s or time > 1.0 then 1.0 else 2.0;
//   constant Integer fixedPair.n = 2;
//   parameter Real fixedPair.a = 3.0;
//   parameter Real fixedPair.b = 1.0;
//   final parameter Real fixedSum = 8.0;
//   constant Integer notFixedPair.n = 2;
//   parameter Real notFixedPair.a(fixed = false);
//   parameter Real notFixedPair.b = 1.0;
//   parameter Real notFixedSum = EvaluateRecord1.sumPair(notFixedPair);
// initial equation
//   notFixedPair.a = 2.0 * k;
// equation
//   if constantBinding.e then
//     constantBinding.y ^ 3.0 + constantBinding.y = time;
//   else
//     constantBinding.y = time;
//   end if;
//   constantBinding.z = if constantBinding.e then 1.0 else 2.0;
//   if parameterBinding.e then
//     parameterBinding.y ^ 3.0 + parameterBinding.y = time;
//   else
//     parameterBinding.y = time;
//   end if;
//   parameterBinding.z = if parameterBinding.e then 1.0 else 2.0;
//   if partlyEvaluated.e then
//     partlyEvaluated.y ^ 3.0 + partlyEvaluated.y = time;
//   else
//     partlyEvaluated.y = time;
//   end if;
//   partlyEvaluated.z = if partlyEvaluated.e then 1.0 else partlyEvaluated.definition.data.a;
// end EvaluateRecord1;
// endResult
