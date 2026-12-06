// name: MergeComponents12
// keywords:
// status: correct
// teardown_command: rm MergeComponents12_merged_table.json
//
// Components with the same redeclaration and with each modifiers are merged.
// Equal bindings of direct elements get each, differing each bindings are
// filled over the dimensions of the modified element.
//

model Gas
  constant Integer nx = 2;
end Gas;

model GasA
  extends Gas(nx = 3);
end GasA;

model Pipe
  replaceable model GasModel = Gas;
  parameter Integer N = 2;
  Real q[N + 1, GasModel.nx];
equation
  for i in 1:N + 1 loop
    der(q[i, :]) = -q[i, :];
  end for;
end Pipe;

model MergeComponents12
  parameter Integer N = 2;
  Pipe p1(redeclare model GasModel = GasA, N = N, q(each start = 1));
  Pipe p2(redeclare model GasModel = GasA, N = N, q(each start = 2));
  Pipe p3(redeclare model GasModel = GasA, N = N, q(each start = 2));
  annotation(__OpenModelica_commandLineOptions="-d=mergeComponents,-nfScalarize");
end MergeComponents12;

// Result:
// class MergeComponents12
//   final parameter Integer N = 2;
//   final parameter Integer[3] $Pipe1.N = fill(2, 3);
//   Real[3, 3, 3] $Pipe1.q(start = {fill(1.0, 3, 3), fill(2.0, 3, 3), fill(2.0, 3, 3)});
// equation
//   for $i0 in 1:3 loop
//     for i in 1:3 loop
//       der($Pipe1[$i0].q[i,:]) = -$Pipe1[$i0].q[i,:];
//     end for;
//   end for;
// end MergeComponents12;
// endResult
