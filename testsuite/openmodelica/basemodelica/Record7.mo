// name: Record7
// status: correct
//
// Modifiers of records in a function.

model Record7
  record R
    Real x;
    Real y = 5;
  end R;

  record S
    R r;
    Real z[2];
  end S;

  function f
    input Real u;
    output S s[2](each r(x = 2*u), z = {{u, 1}, {2, 3}});
  protected
    R q(x = u);
  algorithm
    s[1].r.y := q.x;
  end f;

  S s[2] = f(time);
  annotation(__OpenModelica_commandLineOptions="-f");
end Record7;

// Result:
// //! base 0.1.0
// package 'Record7'
//   function 'Record7.f'
//     input Real 'u';
//     output 'S' 's'[2];
//     'R' 'q'('x' = 'u');
//   algorithm
//     for '$i0' in 1:2 loop
//       's'['$i0'].'r'.'x' := 2.0*'u';
//     end for;
//
//     for '$i0' in 1:2 loop
//       's'['$i0'].'z' := ({{'u', 1.0}, {2.0, 3.0}})['$i0'];
//     end for;
//
//     's'[1].'r'.'y' := 'q'.'x';
//   end 'Record7.f';
//
//   record 'S'
//     'R' 'r';
//     Real 'z'[2];
//   end 'S';
//
//   record 'R'
//     Real 'x';
//     Real 'y' = 5.0;
//   end 'R';
//
//   model 'Record7'
//     'S' 's'[2];
//   equation
//     's' = {('Record7.f'(time))[1], ('Record7.f'(time))[2]};
//   end 'Record7';
// end 'Record7';
// endResult
