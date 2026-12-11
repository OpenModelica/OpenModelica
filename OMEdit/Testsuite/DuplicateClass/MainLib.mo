package MainLib
  model MainModel
    BaseLib.SomeModel someModel;
  end MainModel;
  annotation(version = "2.0.0", uses(BaseLib(version = "1.0.0")));
end MainLib;
