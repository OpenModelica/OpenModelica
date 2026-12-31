// name: WhenNested3
// keywords: when
// status: correct
//
// Checks that a when-equation in a class that's only used for lookup from
// another when-equation isn't seen as nested.
//

model A
  encapsulated type E = enumeration(a, b);
  Integer i(start = 0, fixed = true);
equation
  when time > 1 then
    i = 1;
  end when;
end A;

model WhenNested3
  Integer j(start = 0, fixed = true);
equation
  when time > 2 then
    j = Integer(A.E.b);
  end when;
end WhenNested3;

// Result:
// class WhenNested3
//   Integer j(start = 0, fixed = true);
// equation
//   when time > 2.0 then
//     j = 2;
//   end when;
// end WhenNested3;
// endResult
