/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

/*
 * @author Adeel Asghar <adeel.asghar@liu.se>
 */

#ifndef MODELICAVALUE_H
#define MODELICAVALUE_H

#include <QObject>

class LocalsTreeItem;
class ModelicaValue : public QObject
{
  Q_OBJECT
public:
  ModelicaValue(LocalsTreeItem *pLocalsTreeItem);
  LocalsTreeItem* getLocalsTreeItem() {return mpLocalsTreeItem;}
  void setValue(QString value) {mValue = value;}
  QString getValue() {return mValue;}
  virtual QString getValueString() = 0;
  virtual void retrieveChildrenSize() = 0;
  virtual void setChildrenSize(QString size) = 0;
  virtual bool hasChildren() = 0;
  virtual void retrieveChildren() = 0;
protected:
  LocalsTreeItem *mpLocalsTreeItem;
  QString mValue;
};

class ModelicaCoreValue : public ModelicaValue
{
  Q_OBJECT
public:
  ModelicaCoreValue(LocalsTreeItem *pLocalsTreeItem);
  QString getValueString();
  void retrieveChildrenSize() {}
  void setChildrenSize(QString size) {Q_UNUSED(size);}
  bool hasChildren() {return false;}
  void retrieveChildren() {}
};

#endif // MODELICAVALUE_H
