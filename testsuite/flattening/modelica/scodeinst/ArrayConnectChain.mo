// name: ArrayConnectChain
// keywords: array connect, chain, #8014
// status: correct
// cflags: --newBackend -d=arrayConnect
//
// All elements of a chain are in one connection set, also if the chain is short.

connector Port
  Real v;
  flow Real i;
end Port;

model M
  Port port;
equation
  port.v = 10 * port.i;
end M;

model Chain
  parameter Integer N;
  M m[N];
equation
  for i in 1:N-1 loop
    connect(m[i].port, m[i+1].port);
  end for;
end Chain;

model ReversedChain
  parameter Integer N;
  M m[N];
equation
  for i in 1:N-1 loop
    connect(m[i+1].port, m[i].port);
  end for;
end ReversedChain;

model ArrayConnectChain
  Chain c2(N = 2);
  Chain c3(N = 3);
  Chain c4(N = 4);
  Chain c7(N = 7);
  ReversedChain r3(N = 3);
  ReversedChain r5(N = 5);
end ArrayConnectChain;

// Result:
// class ArrayConnectChain
//   final parameter Integer c2.N = 2;
//   Real[2] c2.m.port.v;
//   Real[2] c2.m.port.i;
//   final parameter Integer c3.N = 3;
//   Real[3] c3.m.port.v;
//   Real[3] c3.m.port.i;
//   final parameter Integer c4.N = 4;
//   Real[4] c4.m.port.v;
//   Real[4] c4.m.port.i;
//   final parameter Integer c7.N = 7;
//   Real[7] c7.m.port.v;
//   Real[7] c7.m.port.i;
//   final parameter Integer r3.N = 3;
//   Real[3] r3.m.port.v;
//   Real[3] r3.m.port.i;
//   final parameter Integer r5.N = 5;
//   Real[5] r5.m.port.v;
//   Real[5] r5.m.port.i;
// equation
//   for $i0 in 1:2 loop
//     c2.m[$i0].port.v = 10.0 * c2.m[$i0].port.i;
//   end for;
//   for $i1 in 1:3 loop
//     c3.m[$i1].port.v = 10.0 * c3.m[$i1].port.i;
//   end for;
//   for $i2 in 1:4 loop
//     c4.m[$i2].port.v = 10.0 * c4.m[$i2].port.i;
//   end for;
//   for $i3 in 1:7 loop
//     c7.m[$i3].port.v = 10.0 * c7.m[$i3].port.i;
//   end for;
//   for $i4 in 1:3 loop
//     r3.m[$i4].port.v = 10.0 * r3.m[$i4].port.i;
//   end for;
//   for $i5 in 1:5 loop
//     r5.m[$i5].port.v = 10.0 * r5.m[$i5].port.i;
//   end for;
//   c2.m[2].port.v = c2.m[1].port.v;
//   c2.m[1].port.i + c2.m[2].port.i = 0.0;
//   c3.m[3].port.v = c3.m[1].port.v;
//   c3.m[2].port.v = c3.m[1].port.v;
//   c3.m[3].port.i + c3.m[2].port.i + c3.m[1].port.i = 0.0;
//   c4.m[4].port.v = c4.m[1].port.v;
//   c4.m[2].port.v = c4.m[1].port.v;
//   c4.m[3].port.v = c4.m[1].port.v;
//   c4.m[4].port.i + c4.m[1].port.i + c4.m[3].port.i + c4.m[2].port.i = 0.0;
//   for $i6 in 2:6 loop
//     c7.m[$i6].port.v = c7.m[1].port.v;
//   end for;
//   c7.m[7].port.v = c7.m[1].port.v;
//   c7.m[7].port.i + c7.m[1].port.i + sum(c7.m[2:6].port.i) = 0.0;
//   r3.m[2].port.v = r3.m[1].port.v;
//   r3.m[3].port.v = r3.m[1].port.v;
//   r3.m[2].port.i + r3.m[1].port.i + r3.m[3].port.i = 0.0;
//   r5.m[5].port.v = r5.m[1].port.v;
//   for $i6 in 2:4 loop
//     r5.m[$i6].port.v = r5.m[1].port.v;
//   end for;
//   r5.m[5].port.i + sum(r5.m[2:4].port.i) + r5.m[1].port.i = 0.0;
// end ArrayConnectChain;
// endResult
