// name:     InStreamZeroFlow
// keywords: stream inStream connector protected unconnected
// status:   correct
//
// The protected port int of Wall cannot be connected from outside, so its flow
// is zero and it does not contribute to the stream variables of the other ports,
// see MLS 3.7, section 15.2.

connector Port
  Real p;
  flow Real m_flow;
  stream Real h_outflow;
end Port;

model Source
  Port port;
  parameter Real p0;
  parameter Real h0;
  Real h = inStream(port.h_outflow);
equation
  port.p = p0;
  port.h_outflow = h0;
end Source;

model Pipe
  Port a, b;
  Real ha = inStream(a.h_outflow);
  Real hb = inStream(b.h_outflow);
equation
  a.m_flow = a.p - b.p;
  a.m_flow + b.m_flow = 0;
  a.h_outflow = hb;
  b.h_outflow = ha;
end Pipe;

model Wall
  Port a, b;
  Pipe pipe;
protected
  Port int;
equation
  connect(a, int);
  connect(int, pipe.a);
  connect(pipe.b, b);
end Wall;

model InStreamZeroFlow
  Source s1(p0 = 2, h0 = 10);
  Source s2(p0 = 1, h0 = 20);
  Wall w;
equation
  connect(s1.port, w.a);
  connect(w.b, s2.port);
end InStreamZeroFlow;

// Result:
// class InStreamZeroFlow
//   Real s1.port.p;
//   Real s1.port.m_flow;
//   Real s1.port.h_outflow;
//   parameter Real s1.p0 = 2.0;
//   parameter Real s1.h0 = 10.0;
//   Real s1.h = w.a.h_outflow;
//   Real s2.port.p;
//   Real s2.port.m_flow;
//   Real s2.port.h_outflow;
//   parameter Real s2.p0 = 1.0;
//   parameter Real s2.h0 = 20.0;
//   Real s2.h = w.b.h_outflow;
//   Real w.a.p;
//   Real w.a.m_flow;
//   Real w.a.h_outflow;
//   Real w.b.p;
//   Real w.b.m_flow;
//   Real w.b.h_outflow;
//   Real w.pipe.a.p;
//   Real w.pipe.a.m_flow;
//   Real w.pipe.a.h_outflow;
//   Real w.pipe.b.p;
//   Real w.pipe.b.m_flow;
//   Real w.pipe.b.h_outflow;
//   Real w.pipe.ha = s1.port.h_outflow;
//   Real w.pipe.hb = s2.port.h_outflow;
//   protected Real w.int.p;
//   protected Real w.int.m_flow;
//   protected Real w.int.h_outflow;
// equation
//   w.int.p = w.pipe.a.p;
//   w.int.p = w.a.p;
//   w.pipe.a.m_flow - w.int.m_flow - w.a.m_flow = 0.0;
//   w.a.h_outflow = w.pipe.a.h_outflow " equation generated from stream connection";
//   w.int.h_outflow = $OMC$inStreamDiv(($OMC$PositiveMax(w.a.m_flow, 1e-7) * s1.port.h_outflow + $OMC$PositiveMax(-w.pipe.a.m_flow, 1e-7) * w.pipe.a.h_outflow) / ($OMC$PositiveMax(w.a.m_flow, 1e-7) + $OMC$PositiveMax(-w.pipe.a.m_flow, 1e-7)), 0) " equation generated from stream connection";
//   w.pipe.b.p = w.b.p;
//   w.pipe.b.h_outflow = w.b.h_outflow;
//   s1.port.p = w.a.p;
//   w.b.p = s2.port.p;
//   w.a.m_flow + s1.port.m_flow = 0.0;
//   w.b.m_flow + s2.port.m_flow = 0.0;
//   w.pipe.b.m_flow - w.b.m_flow = 0.0;
//   w.int.m_flow = 0.0;
//   s1.port.p = s1.p0;
//   s1.port.h_outflow = s1.h0;
//   s2.port.p = s2.p0;
//   s2.port.h_outflow = s2.h0;
//   w.pipe.a.m_flow = w.pipe.a.p - w.pipe.b.p;
//   w.pipe.a.m_flow + w.pipe.b.m_flow = 0.0;
//   w.pipe.a.h_outflow = w.pipe.hb;
//   w.pipe.b.h_outflow = w.pipe.ha;
// end InStreamZeroFlow;
// endResult
