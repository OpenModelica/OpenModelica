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

#include "FunctionArgumentDialog.h"

#include "LibraryTreeWidget.h"
#include "MainWindow.h"
#include "Model.h"
#include "OMC/OMCProxy.h"
#include "Util/Helper.h"

#include <QDialogButtonBox>
#include <QGridLayout>
#include <QLineEdit>

FunctionArgumentDialog::FunctionArgumentDialog(LibraryTreeItem *pLibraryTreeItem, QWidget *parent):
  QDialog(parent), mpLibraryTreeItem(pLibraryTreeItem)
{
  setWindowTitle(QString("%1 - %2 - %3").arg(Helper::applicationName, Helper::callFunction, pLibraryTreeItem->getNameStructure()));
  setMinimumWidth(400);

  QVBoxLayout *pMainLayout = new QVBoxLayout;
  pMainLayout->setAlignment(Qt::AlignTop);
  // Function description
  QGroupBox *pDescriptionGroupBox = new QGroupBox(Helper::description);
  QVBoxLayout *pDescriptionLayout = new QVBoxLayout;
  pDescriptionGroupBox->setAlignment(Qt::AlignTop);
  pDescriptionLayout->addWidget(new Label(mpLibraryTreeItem->mClassInformation.comment));
  pDescriptionGroupBox->setLayout(pDescriptionLayout);
  pMainLayout->addWidget(pDescriptionGroupBox);

  // Function arguments
  QGroupBox *pInputsGroupBox = new QGroupBox(Helper::inputs);
  QGridLayout *pInputsGridLayout = new QGridLayout;
  pInputsGridLayout->setAlignment(Qt::AlignTop);
  ModelInstance::Model model(MainWindow::instance()->getOMCProxy()->getModelInstance(mpLibraryTreeItem->getNameStructure()));
  addInputs(&model, pInputsGridLayout);

  pInputsGroupBox->setLayout(pInputsGridLayout);
  pMainLayout->addWidget(pInputsGroupBox);

  QDialogButtonBox *pButtons = new QDialogButtonBox(
        QDialogButtonBox::StandardButton::Ok |
        QDialogButtonBox::StandardButton::Cancel);
  pMainLayout->addWidget(pButtons);
  connect(pButtons, &QDialogButtonBox::accepted, this, &FunctionArgumentDialog::accept);
  connect(pButtons, &QDialogButtonBox::rejected, this, &FunctionArgumentDialog::reject);

  setLayout(pMainLayout);
}

/*!
 * \brief FunctionArgumentDialog::addInputs
 * Adds an editor for each input of the function, also for the inherited ones.
 * \param pModel
 * \param pLayout
 */
void FunctionArgumentDialog::addInputs(const ModelInstance::Model *pModel, QGridLayout *pLayout)
{
  foreach (const ModelInstance::Element *pElement, pModel->getElements()) {
    if (pElement->isExtend()) {
      if (pElement->getModel()) {
        addInputs(pElement->getModel(), pLayout);
      }
    } else if (pElement->isComponent() && pElement->isPublic() && pElement->getDirectionPrefix() == "input") {
      const int row = mInputs.size();
      pLayout->addWidget(new Label(pElement->getName()), row, 0);
      QLineEdit *pEditor = new QLineEdit;
      pLayout->addWidget(pEditor, row, 1);
      pLayout->addWidget(new Label(pElement->getComment()), row, 2);
      mInputs.append(qMakePair(pEditor, pElement->getRootType() == "String"));
    }
  }
}

QString FunctionArgumentDialog::getFunctionCallCommand()
{
  QStringList arguments;
  for (const auto &input : std::as_const(mInputs)) {
    const QString value = input.first->text();
    arguments.append(input.second ? "\"" + value + "\"" : value);
  }
  return mpLibraryTreeItem->getNameStructure() + "(" + arguments.join(", ") + ")";
}
