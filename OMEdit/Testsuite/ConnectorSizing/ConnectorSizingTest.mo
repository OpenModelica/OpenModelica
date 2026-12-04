package ConnectorSizingTest
  expandable connector Bus
    extends Modelica.Icons.SignalBus;
  end Bus;

  model M
    Modelica.Fluid.Vessels.ClosedVolume volume(redeclare package Medium = Modelica.Media.Air.SimpleAir, V = 1, use_portsData = false) annotation(
      Placement(transformation(origin = {-28, -6}, extent = {{-10, -10}, {10, 10}})));
    inner Modelica.Fluid.System system annotation(
      Placement(transformation(origin = {30, -48}, extent = {{-10, -10}, {10, 10}})));
    Modelica.Fluid.Sources.MassFlowSource_T boundary(redeclare package Medium = Modelica.Media.Air.SimpleAir) annotation(
      Placement(transformation(origin = {-70, -48}, extent = {{-10, -10}, {10, 10}})));
    Modelica.Fluid.Sources.MassFlowSource_T boundary1(redeclare package Medium = Modelica.Media.Air.SimpleAir) annotation(
      Placement(transformation(origin = {-70, 30}, extent = {{-10, -10}, {10, 10}})));
    Bus bus annotation(
      Placement(transformation(origin = {40, 40}, extent = {{-10, -10}, {10, 10}})));
  end M;
  annotation(
    uses(Modelica(version = "4.1.0")));
end ConnectorSizingTest;
