// name: ComponentArraySizes1
// keywords:
// status: correct
//
// The records in layers have arrays with different sizes and equal values.
//

record Mat
  parameter Integer n = 2;
end Mat;

record Con
  parameter Integer nLay;
  parameter Mat material[nLay];
  final parameter Integer n[nLay] = {material[i].n for i in 1:nLay};
end Con;

model Lay
  parameter Integer n2 = 1;
  final parameter Integer n = max(n2, 2);
  Real T[n] = {i*time for i in 1:n};
end Lay;

model Multi
  parameter Con layers;
  final parameter Integer nLay = size(layers.material, 1);
  Lay lay[nLay](final n2 = {layers.n[i] for i in 1:nLay});
end Multi;

model ComponentArraySizes1
  parameter Mat a;
  parameter Con roof(nLay = 1, material = {a});
  parameter Con wall(nLay = 2, material = {a, a});
  Multi m[2](layers = {roof, wall});
end ComponentArraySizes1;

// Result:
// class ComponentArraySizes1
//   parameter Integer a.n = 2;
//   final parameter Integer roof.nLay = 1;
//   parameter Integer roof.material[1].n = a.n;
//   final parameter Integer roof.n[1] = 2;
//   final parameter Integer wall.nLay = 2;
//   parameter Integer wall.material[1].n = a.n;
//   parameter Integer wall.material[2].n = a.n;
//   final parameter Integer wall.n[1] = 2;
//   final parameter Integer wall.n[2] = 2;
//   final parameter Integer m[1].layers.nLay = 1;
//   parameter Integer m[1].layers.material[1].n = roof.material[1].n;
//   final parameter Integer m[1].layers.n[1] = 2;
//   final parameter Integer m[1].nLay = 1;
//   final parameter Integer m[1].lay[1].n2 = 2;
//   final parameter Integer m[1].lay[1].n = 2;
//   Real m[1].lay[1].T[1];
//   Real m[1].lay[1].T[2];
//   final parameter Integer m[2].layers.nLay = 2;
//   parameter Integer m[2].layers.material[1].n = wall.material[1].n;
//   parameter Integer m[2].layers.material[2].n = wall.material[2].n;
//   final parameter Integer m[2].layers.n[1] = 2;
//   final parameter Integer m[2].layers.n[2] = 2;
//   final parameter Integer m[2].nLay = 2;
//   final parameter Integer m[2].lay[1].n2 = 2;
//   final parameter Integer m[2].lay[1].n = 2;
//   Real m[2].lay[1].T[1];
//   Real m[2].lay[1].T[2];
//   final parameter Integer m[2].lay[2].n2 = 2;
//   final parameter Integer m[2].lay[2].n = 2;
//   Real m[2].lay[2].T[1];
//   Real m[2].lay[2].T[2];
// equation
//   m[1].lay[1].T = array(/*Real*/(i) * time for i in 1:2);
//   m[2].lay[1].T = array(/*Real*/(i) * time for i in 1:2);
//   m[2].lay[2].T = array(/*Real*/(i) * time for i in 1:2);
// end ComponentArraySizes1;
// endResult
