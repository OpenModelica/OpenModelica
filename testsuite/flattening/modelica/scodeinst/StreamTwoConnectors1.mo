// name: StreamTwoConnectors1
// keywords: stream min
// status: correct
//
// One inside and one outside connector: the stream variables are equal, also
// if the flow has only one direction (MLS 3.7, section 15.2). With more
// connectors, those without a flow out of the component are left out.
//

connector C
  Real p;
  flow Real m;
  stream Real h;
end C;

model Source
  C c;
equation
  c.p = 1;
  c.h = 10;
end Source;

model Sink
  C c(m(min = 0));
equation
  c.m = c.p;
  c.h = 77;
end Sink;

model One
  C c;
  Sink s;
equation
  connect(c, s.c);
end One;

model Two
  C c;
  Sink s1, s2;
equation
  connect(c, s1.c);
  connect(c, s2.c);
end Two;

model StreamTwoConnectors1
  Source a;
  One b;
  Source d;
  Two e;
equation
  connect(a.c, b.c);
  connect(d.c, e.c);
end StreamTwoConnectors1;
// Result:
// class StreamTwoConnectors1
//   Real a.c.p;
//   Real a.c.m;
//   Real a.c.h;
//   Real b.c.p;
//   Real b.c.m;
//   Real b.c.h;
//   Real b.s.c.p;
//   Real b.s.c.m(min = 0.0);
//   Real b.s.c.h;
//   Real d.c.p;
//   Real d.c.m;
//   Real d.c.h;
//   Real e.c.p;
//   Real e.c.m;
//   Real e.c.h;
//   Real e.s1.c.p;
//   Real e.s1.c.m(min = 0.0);
//   Real e.s1.c.h;
//   Real e.s2.c.p;
//   Real e.s2.c.m(min = 0.0);
//   Real e.s2.c.h;
// equation
//   b.c.p = b.s.c.p;
//   b.s.c.m - b.c.m = 0.0;
//   b.s.c.h = b.c.h;
//   e.c.p = e.s2.c.p;
//   e.c.p = e.s1.c.p;
//   e.c.h = 0 " equation generated from stream connection";
//   a.c.p = b.c.p;
//   d.c.p = e.c.p;
//   b.c.m + a.c.m = 0.0;
//   e.c.m + d.c.m = 0.0;
//   e.s2.c.m + e.s1.c.m - e.c.m = 0.0;
//   a.c.p = 1.0;
//   a.c.h = 10.0;
//   b.s.c.m = b.s.c.p;
//   b.s.c.h = 77.0;
//   d.c.p = 1.0;
//   d.c.h = 10.0;
//   e.s1.c.m = e.s1.c.p;
//   e.s1.c.h = 77.0;
//   e.s2.c.m = e.s2.c.p;
//   e.s2.c.h = 77.0;
// end StreamTwoConnectors1;
// endResult
