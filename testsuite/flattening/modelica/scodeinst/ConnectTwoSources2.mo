// name: ConnectTwoSources2
// keywords: connect, input, output
// status: correct
//
// Two connected outputs of components.
//

connector RealInput = input Real;
connector RealOutput = output Real;

connector C
  output Real x;
  input Real y;
end C;

model Source
  C c;
  RealOutput y = time;
equation
  c.x = c.y;
end Source;

model ConnectTwoSources2
  Source s1, s2;
equation
  connect(s1.c, s2.c);
end ConnectTwoSources2;

// Result:
// class ConnectTwoSources2
//   Real s1.c.x;
//   Real s1.c.y;
//   Real s1.y = time;
//   Real s2.c.x;
//   Real s2.c.y;
//   Real s2.y = time;
// equation
//   s1.c.x = s2.c.x;
//   s1.c.y = s2.c.y;
//   s1.c.x = s1.c.y;
//   s2.c.x = s2.c.y;
// end ConnectTwoSources2;
// [flattening/modelica/scodeinst/ConnectTwoSources2.mo:26:3-26:22:writable] Warning: Connecting two signal sources while connecting s1.c.x to s2.c.x.
//
// endResult
