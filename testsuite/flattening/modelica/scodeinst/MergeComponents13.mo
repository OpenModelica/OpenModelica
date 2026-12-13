// name: MergeComponents13
// keywords:
// status: correct
// teardown_command: rm MergeComponents13_merged_table.json
//
// The empty consMatrix of the merged pipes has the type Real[3, 2, 0].
//

function buildMatrix
  input Integer n;
  input Integer m;
  output Real A[n, m] = ones(n, m);
end buildMatrix;

model Pipe
  parameter Integer N = 2;
  parameter Integer Ncons = 0;
  parameter Real qc[Ncons] = ones(Ncons);
  Real consMatrix[N, Ncons] = buildMatrix(N, Ncons) annotation(Evaluate = true);
  Real qcons[N];
  Real x[N](each start = 1, each fixed = true);
equation
  qcons = consMatrix*qc;
  der(x) = -x + qcons;
end Pipe;

model MergeComponents13
  Pipe p1, p2, p3;
  annotation(__OpenModelica_commandLineOptions="-d=mergeComponents,-nfScalarize");
end MergeComponents13;

// Result:
// class MergeComponents13
//   final parameter Integer[3] $Pipe1.N = fill(2, 3);
//   final parameter Integer[3] $Pipe1.Ncons = fill(0, 3);
//   Real[3, 2] $Pipe1.qcons;
//   Real[3, 2] $Pipe1.x(start = fill(1.0, 3, 2), fixed = fill(true, 3, 2));
// equation
//   for $i2 in 1:3 loop
//   end for;
//   for $i1 in 1:3 loop
//     $Pipe1[$i1].qcons = {{{}, {}}, {{}, {}}, {{}, {}}}[$i1,1:2,1:0] * {{}, {}, {}}[$i1,1:0];
//   end for;
//   for $i0 in 1:3 loop
//     der($Pipe1[$i0].x) = $Pipe1[$i0].qcons - $Pipe1[$i0].x;
//   end for;
// end MergeComponents13;
// endResult
