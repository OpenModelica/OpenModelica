// name: Record8
// keywords:
// status: correct
//
// Records in records, and arrays of records.
//

model Record8
  record R
    Real x(start = 1);
    parameter Integer n = 2;
  end R;

  record S
    R r[2];
    R q;
    Real y[3];
  end S;

  model A
    S s(q(x = 1));
    Real k = 5;
  equation
    s.r.x = {1, time};
    s.y = {1, 2, 3};
  end A;

  parameter R p[2] = {R(1, 3), R(2, 4)};
  R r1;
  Real afterR1 = 3;
  S s1;
  Real afterS1 = 4;
  S s2[2];
  Real afterS2 = 5;
  A a[2];
equation
  r1.x = 1;
  s1.r[1].x = 1;
  s1.r[2].x = 2;
  s1.q.x = 3;
  s1.y = {1, 2, 3};
  for i in 1:2 loop
    s2[i].r.x = {i, 2*i};
    s2[i].q.x = 1;
    s2[i].y[:] = {1, 2, 3};
  end for;
  annotation(__OpenModelica_commandLineOptions="-f");
end Record8;

// Result:
// //! base 0.1.0
// package 'Record8'
//   record 'R'
//     Real 'x'(start = 1.0);
//     parameter Integer 'n' = 2;
//   end 'R';
//
//   record 'S'
//     'R' 'r'[2];
//     'R' 'q';
//     Real 'y'[3];
//   end 'S';
//
//   model 'Record8'
//     parameter 'R' 'p'[2]('x'(start = {1.0, 1.0})) = {'R'(1.0, 3), 'R'(2.0, 4)};
//     'R' 'r1'('x'(start = 1.0));
//     Real 'afterR1' = 3.0;
//     'S' 's1'('r'('x'(start = {1.0, 1.0})), 'q'('x'(start = 1.0)));
//     Real 'afterS1' = 4.0;
//     'S' 's2'[2]('r'('x'(start = {{1.0, 1.0}, {1.0, 1.0}})), 'q'('x'(start = {1.0, 1.0})));
//     Real 'afterS2' = 5.0;
//     'S' 'a[1].s'('r'('x'(start = {1.0, 1.0})), 'q'('x'(start = 1.0)) = 'R'(1.0, 2));
//     Real 'a[1].k' = 5.0;
//     'S' 'a[2].s'('r'('x'(start = {1.0, 1.0})), 'q'('x'(start = 1.0)) = 'R'(1.0, 2));
//     Real 'a[2].k' = 5.0;
//   equation
//     'a[1].s'.'r'.'x' = {1.0, time};
//     'a[1].s'.'y' = {1.0, 2.0, 3.0};
//     'a[2].s'.'r'.'x' = {1.0, time};
//     'a[2].s'.'y' = {1.0, 2.0, 3.0};
//     'r1'.'x' = 1.0;
//     's1'.'r'[1].'x' = 1.0;
//     's1'.'r'[2].'x' = 2.0;
//     's1'.'q'.'x' = 3.0;
//     's1'.'y' = {1.0, 2.0, 3.0};
//     's2'[1].'r'.'x' = {1.0, 2.0};
//     's2'[1].'q'.'x' = 1.0;
//     's2'[1].'y'[:] = {1.0, 2.0, 3.0};
//     's2'[2].'r'.'x' = {2.0, 4.0};
//     's2'[2].'q'.'x' = 1.0;
//     's2'[2].'y'[:] = {1.0, 2.0, 3.0};
//   end 'Record8';
// end 'Record8';
// endResult
