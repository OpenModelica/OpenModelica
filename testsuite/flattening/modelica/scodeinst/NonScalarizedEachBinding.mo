// name: NonScalarizedEachBinding
// keywords: each, Base Modelica
// status: correct
// cflags: -f -d=nonfScalarize
//
// A binding with each has the dimensions of the component arrays.
// See issue #8230.
//

model NonScalarizedEachBinding
  model M
    parameter Real p;
    Real x(start = 3);
  equation
    der(x) = p;
  end M;

  model Q
    M m[2];
  end Q;

  parameter Real a = 3;
  M m1[2](each p = 2);
  M m2[2](each p = a);
  Q q[3](m(each p = 2));
end NonScalarizedEachBinding;

// Result:
// //! base 0.1.0
// package 'NonScalarizedEachBinding'
//   model 'NonScalarizedEachBinding'
//     parameter Real 'a' = 3.0;
//     parameter Real 'm1.p'[2] = fill(2.0, 2);
//     Real 'm1.x'[2](each start = 3.0);
//     parameter Real 'm2.p'[2] = fill('a', 2);
//     Real 'm2.x'[2](each start = 3.0);
//     parameter Real 'q.m.p'[3, 2] = fill(2.0, 3, 2);
//     Real 'q.m.x'[3, 2](each start = 3.0);
//   equation
//     for '$i0' in 1:2 loop
//       der('m1.x'['$i0']) = 'm1.p'['$i0'];
//     end for;
//
//     for '$i1' in 1:2 loop
//       der('m2.x'['$i1']) = 'm2.p'['$i1'];
//     end for;
//
//     for '$i3' in 1:3 loop
//       for '$i2' in 1:2 loop
//         der('q.m.x'['$i3','$i2']) = 'q.m.p'['$i3','$i2'];
//       end for;
//     end for;
//   end 'NonScalarizedEachBinding';
// end 'NonScalarizedEachBinding';
// endResult
